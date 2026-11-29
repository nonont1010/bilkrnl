//! Debugger session wrapping real bilkrnl-core SoftISA + chamber (host only).

use bilkrnl_core::budget::ResourceBudget;
use bilkrnl_core::cap::Cap;
use bilkrnl_core::chamber::{chamber_ratify, ChamberDecision};
use bilkrnl_core::digest::{hex32, sha256};
use bilkrnl_core::enclave::artifact_digest;
use bilkrnl_core::isa::{
    fixture_policy_pass_program, fixture_rev4_pass_program, fixture_rot4_pass_program,
    fixture_sum4_pass_program, EnclaveResult, ExitReason, Vm,
};
use bilkrnl_core::{
    job_list, AttestationDecision, AttestationLog, AttestationRecord, PolicyStore,
};
use serde::Serialize;

use crate::decode::{self, DecodedOp};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Loaded,
    Halted,
    Disposed,
    Ratified,
    Rejected,
}

#[derive(Clone, Debug, Serialize)]
pub struct TimelineEvent {
    pub seq: u32,
    pub kind: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub phase: Phase,
    pub job: Option<String>,
    pub regs: Option<RegsView>,
    pub next: Option<NextOpView>,
    pub out_hex: String,
    pub mem_hex: String,
    pub mem_window: u32,
    pub code_len: u32,
    pub digests: DigestsView,
    pub decision: Option<String>,
    pub reject_reason: Option<String>,
    pub timeline: Vec<TimelineEvent>,
    pub attest: Vec<AttestView>,
    pub budget: Option<BudgetView>,
    pub jobs: Vec<JobView>,
    pub os_ops: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RegsView {
    pub acc: u8,
    pub pc: u32,
    pub caps: String,
    pub cycles: u64,
    pub mem_high_water: u16,
}

#[derive(Clone, Debug, Serialize)]
pub struct NextOpView {
    pub mnemonic: String,
    pub text: String,
    pub raw_hex: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DigestsView {
    pub code: Option<String>,
    pub out: Option<String>,
    pub artifact: Option<String>,
    pub policy: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BudgetView {
    pub max_cycles: u64,
    pub max_out_bytes: u32,
    pub max_mem_pages: u16,
}

#[derive(Clone, Debug, Serialize)]
pub struct JobView {
    pub id: u32,
    pub name: String,
    pub image_digest: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AttestView {
    pub decision: String,
    pub image: String,
    pub policy: String,
    pub artifact: String,
}

pub struct Session {
    phase: Phase,
    job: Option<String>,
    vm: Option<Vm>,
    result: Option<EnclaveResult>,
    policy_digest: Option<[u8; 32]>,
    artifact: Option<[u8; 32]>,
    decision: Option<String>,
    reject_reason: Option<String>,
    timeline: Vec<TimelineEvent>,
    attest: AttestationLog,
    seq: u32,
    last_step: Option<DecodedOp>,
    final_acc: Option<u8>,
    final_pc: Option<u32>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self {
            phase: Phase::Idle,
            job: None,
            vm: None,
            result: None,
            policy_digest: None,
            artifact: None,
            decision: None,
            reject_reason: None,
            timeline: Vec::new(),
            attest: AttestationLog::new(),
            seq: 0,
            last_step: None,
            final_acc: None,
            final_pc: None,
        }
    }

    fn push(&mut self, kind: &str, detail: impl Into<String>) {
        self.seq = self.seq.wrapping_add(1);
        self.timeline.push(TimelineEvent {
            seq: self.seq,
            kind: kind.to_string(),
            detail: detail.into(),
        });
        if self.timeline.len() > 200 {
            self.timeline.remove(0);
        }
    }

    fn job_image(name: &str) -> Option<(u32, Vec<u8>, ResourceBudget)> {
        match name {
            "policy" => {
                let (e, c) = fixture_policy_pass_program();
                Some((e, c, ResourceBudget::new(128, 8, 1)))
            }
            "rev4" => {
                let (e, c) = fixture_rev4_pass_program();
                Some((e, c, ResourceBudget::new(64, 8, 1)))
            }
            "rot4" => {
                let (e, c) = fixture_rot4_pass_program();
                Some((e, c, ResourceBudget::new(64, 8, 1)))
            }
            "sum4" => {
                let (e, c) = fixture_sum4_pass_program();
                Some((e, c, ResourceBudget::new(256, 8, 1)))
            }
            _ => None,
        }
    }

    pub fn load(&mut self, name: &str) -> Result<(), String> {
        let (entry, code, budget) =
            Self::job_image(name).ok_or_else(|| format!("unknown job '{name}'"))?;
        let policy = PolicyStore::lookup(name).ok_or_else(|| format!("no policy for '{name}'"))?;
        let vm = Vm::new(&code, entry, budget, Cap::IoOutBounded)
            .map_err(|_| "Vm::new failed".to_string())?;
        self.phase = Phase::Loaded;
        self.job = Some(name.to_string());
        self.vm = Some(vm);
        self.result = None;
        self.policy_digest = Some(policy.digest);
        self.artifact = None;
        self.decision = None;
        self.reject_reason = None;
        self.last_step = None;
        self.final_acc = None;
        self.final_pc = None;
        self.push("os", format!("PolicyStore::lookup({name})"));
        self.push("os", format!("JobHandle load image={name}"));
        self.push(
            "enclave",
            format!("load {name} entry={entry} code_len={}", code.len()),
        );
        Ok(())
    }

    pub fn step(&mut self) -> Result<(), String> {
        if self.phase != Phase::Loaded {
            return Err("step requires phase=loaded".into());
        }
        let vm = self.vm.as_mut().ok_or("no vm")?;
        let peeked = decode::peek(vm);
        match vm.step() {
            Ok(None) => {
                if let Some(d) = peeked {
                    self.push("cpu", d.text.clone());
                    self.last_step = Some(d);
                }
                Ok(())
            }
            Ok(Some(reason)) => {
                if let Some(d) = peeked {
                    self.push("cpu", format!("{} → {:?}", d.text, reason_label(&reason)));
                    self.last_step = Some(d);
                }
                self.finish_from_vm(reason);
                Ok(())
            }
            Err(kind) => {
                if let Some(d) = peeked {
                    self.push("cpu", format!("{} → fault {:?}", d.text, kind));
                    self.last_step = Some(d);
                }
                self.finish_from_vm(ExitReason::Fault(kind));
                Ok(())
            }
        }
    }

    pub fn run(&mut self, max_steps: u32) -> Result<(), String> {
        if self.phase != Phase::Loaded {
            return Err("run requires phase=loaded".into());
        }
        self.push("os", format!("run (max_steps={max_steps})"));
        for _ in 0..max_steps {
            if self.phase != Phase::Loaded {
                break;
            }
            self.step()?;
        }
        Ok(())
    }

    fn finish_from_vm(&mut self, exit: ExitReason) {
        let vm = self.vm.as_ref().expect("vm");
        self.final_acc = Some(vm.acc);
        self.final_pc = Some(vm.pc);
        let out_digest = sha256(&vm.out);
        let result = EnclaveResult {
            exit,
            out: vm.out.clone(),
            cycles: vm.account.cycles,
            mem_high_water: vm.account.mem_high_water_pages,
            code_digest: vm.code_digest,
            out_digest,
            caps_at_exit: vm.caps,
        };
        self.push(
            "enclave",
            format!(
                "exit={} cycles={} out_len={}",
                reason_label(&result.exit),
                result.cycles,
                result.out.len()
            ),
        );
        self.result = Some(result);
        self.phase = Phase::Halted;
    }

    pub fn dispose(&mut self) -> Result<(), String> {
        if self.phase != Phase::Halted {
            return Err("dispose requires phase=halted (run/step to completion first)".into());
        }
        if let Some(vm) = self.vm.as_mut() {
            vm.zeroize();
        }
        self.phase = Phase::Disposed;
        self.push("chamber", "dispose / zeroize workspace");
        self.push("os", "enclave workspace destroyed — do not trust run yet");
        Ok(())
    }

    pub fn ratify(&mut self) -> Result<(), String> {
        if self.phase != Phase::Disposed {
            return Err("ratify requires phase=disposed (dispose first)".into());
        }
        let name = self.job.clone().ok_or("no job")?;
        let policy = PolicyStore::lookup(&name).ok_or("missing policy")?;
        let result = self.result.clone().ok_or("missing result")?;
        self.push("os", format!("chamber_ratify vs policy '{name}'"));
        let decision = chamber_ratify(&result, &policy.spec);
        let (label, artifact, reject) = match &decision {
            ChamberDecision::Ratified { artifact_digest } => {
                ("RATIFIED".to_string(), Some(*artifact_digest), None)
            }
            ChamberDecision::Reject { reason } => (
                "REJECT".to_string(),
                Some(artifact_digest(&result)),
                Some(format!("{reason:?}")),
            ),
        };
        let art = artifact.unwrap_or([0u8; 32]);
        let att = match label.as_str() {
            "RATIFIED" => AttestationDecision::Ratified,
            _ => AttestationDecision::Reject,
        };
        let _ = self.attest.append(AttestationRecord {
            image_digest: result.code_digest,
            policy_digest: policy.digest,
            artifact_digest: art,
            decision: att,
        });
        self.artifact = Some(art);
        self.decision = Some(label.clone());
        self.reject_reason = reject;
        self.phase = if label == "RATIFIED" {
            Phase::Ratified
        } else {
            Phase::Rejected
        };
        self.push(
            "chamber",
            format!("{label} artifact={}", hex32(&art).as_str()),
        );
        self.push("os", "AttestationLog::append");
        Ok(())
    }

    pub fn reset(&mut self) {
        *self = Self::new();
        self.push("os", "session reset");
    }

    pub fn snapshot(&self) -> Snapshot {
        let jobs: Vec<JobView> = job_list()
            .into_iter()
            .map(|j| JobView {
                id: j.id,
                name: j.name.to_string(),
                image_digest: hex32(&j.image_digest).as_str().to_string(),
            })
            .collect();

        let (regs, next, out_hex, mem_hex, code_len, budget) = if let Some(vm) = &self.vm {
            let window = 64u32.min(vm.mem.len() as u32);
            let mem_slice = &vm.mem[..window as usize];
            let regs = if let Some(r) = &self.result {
                if matches!(
                    self.phase,
                    Phase::Halted | Phase::Disposed | Phase::Ratified | Phase::Rejected
                ) {
                    Some(RegsView {
                        acc: self.final_acc.unwrap_or(0),
                        pc: self.final_pc.unwrap_or(0),
                        caps: cap_name(r.caps_at_exit).to_string(),
                        cycles: r.cycles,
                        mem_high_water: r.mem_high_water,
                    })
                } else {
                    Some(RegsView {
                        acc: vm.acc,
                        pc: vm.pc,
                        caps: cap_name(vm.caps).to_string(),
                        cycles: vm.account.cycles,
                        mem_high_water: vm.account.mem_high_water_pages,
                    })
                }
            } else {
                Some(RegsView {
                    acc: vm.acc,
                    pc: vm.pc,
                    caps: cap_name(vm.caps).to_string(),
                    cycles: vm.account.cycles,
                    mem_high_water: vm.account.mem_high_water_pages,
                })
            };
            (
                regs,
                if self.phase == Phase::Loaded {
                    decode::peek(vm).map(|d| NextOpView {
                        mnemonic: d.mnemonic.to_string(),
                        text: d.text,
                        raw_hex: hex_bytes(&d.raw),
                    })
                } else {
                    None
                },
                hex_bytes(&vm.out),
                hex_bytes(mem_slice),
                vm.code_len,
                Some(BudgetView {
                    max_cycles: vm.budget.max_cycles,
                    max_out_bytes: vm.budget.max_out_bytes,
                    max_mem_pages: vm.budget.max_mem_pages,
                }),
            )
        } else {
            (None, None, String::new(), String::new(), 0, None)
        };

        // After halt, prefer result out buffer for display if vm zeroized.
        let out_hex = if self.phase == Phase::Disposed
            || self.phase == Phase::Ratified
            || self.phase == Phase::Rejected
        {
            self.result
                .as_ref()
                .map(|r| hex_bytes(&r.out))
                .unwrap_or(out_hex)
        } else {
            out_hex
        };

        let digests = DigestsView {
            code: self
                .result
                .as_ref()
                .map(|r| hex32(&r.code_digest).as_str().to_string())
                .or_else(|| {
                    self.vm
                        .as_ref()
                        .map(|v| hex32(&v.code_digest).as_str().to_string())
                }),
            out: self
                .result
                .as_ref()
                .map(|r| hex32(&r.out_digest).as_str().to_string())
                .or_else(|| {
                    self.vm
                        .as_ref()
                        .map(|v| hex32(&sha256(&v.out)).as_str().to_string())
                }),
            artifact: self.artifact.map(|a| hex32(&a).as_str().to_string()),
            policy: self.policy_digest.map(|p| hex32(&p).as_str().to_string()),
        };

        let attest: Vec<AttestView> = self
            .attest
            .iter()
            .map(|r| AttestView {
                decision: r.decision.as_str().to_string(),
                image: hex32(&r.image_digest).as_str().to_string(),
                policy: hex32(&r.policy_digest).as_str().to_string(),
                artifact: hex32(&r.artifact_digest).as_str().to_string(),
            })
            .collect();

        let mut os_ops = vec![
            "PolicyStore (named RatifySpec)".into(),
            "JobHandle registry".into(),
            "AttestationLog append-only".into(),
            "dispose → chamber_ratify → digest".into(),
        ];
        if let Some(j) = &self.job {
            os_ops.insert(0, format!("active job: {j}"));
        }

        Snapshot {
            phase: self.phase,
            job: self.job.clone(),
            regs,
            next,
            out_hex,
            mem_hex,
            mem_window: 64,
            code_len,
            digests,
            decision: self.decision.clone(),
            reject_reason: self.reject_reason.clone(),
            timeline: self.timeline.clone(),
            attest,
            budget,
            jobs,
            os_ops,
        }
    }
}

fn cap_name(c: Cap) -> &'static str {
    match c {
        Cap::None => "None",
        Cap::Compute => "Compute",
        Cap::IoOutBounded => "IoOutBounded",
    }
}

fn reason_label(r: &ExitReason) -> String {
    match r {
        ExitReason::Halt => "Halt".into(),
        ExitReason::BudgetExceeded => "BudgetExceeded".into(),
        ExitReason::Fault(k) => format!("Fault({k:?})"),
    }
}

fn hex_bytes(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
}
