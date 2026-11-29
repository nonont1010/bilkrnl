/* bilvis HUD — drives /api/* against host bilkrnl-core session */

const $ = (id) => document.getElementById(id);

async function api(path, opts = {}) {
  let res;
  try {
    res = await fetch(path, {
      headers: { "Content-Type": "application/json" },
      ...opts,
    });
  } catch (e) {
    throw new Error(
      "server unreachable (Failed to fetch) — is `bilvis serve` still running on this port? " +
        "Restart: cargo run -p bilvis -- serve --open"
    );
  }
  const text = await res.text();
  let data;
  try {
    data = JSON.parse(text);
  } catch {
    data = { error: text || res.statusText };
  }
  if (!res.ok) {
    throw new Error(data.error || res.statusText);
  }
  return data;
}

function setErr(msg) {
  $("err").textContent = msg || "";
}

function shortHex(h) {
  if (!h || h === "—") return "—";
  if (h.length <= 16) return h;
  return h.slice(0, 10) + "…" + h.slice(-8);
}

function render(s) {
  const phase = s.phase || "idle";
  const el = $("phase");
  el.textContent = phase;
  el.className = "phase " + phase;

  const order = ["idle", "loaded", "halted", "disposed", "ratified"];
  const active = phase === "rejected" ? "ratified" : phase;
  const idx = order.indexOf(active);
  document.querySelectorAll("#flow span").forEach((n) => {
    const p = n.getAttribute("data-p");
    const i = order.indexOf(p);
    n.classList.toggle("on", idx >= 0 && i >= 0 && i <= idx);
  });

  const isa = s.isa || "softisa";
  const badge = $("isa-badge");
  badge.textContent = isa.toUpperCase();
  badge.className = "isa-badge " + isa;
  $("cpu-title").textContent =
    isa === "bilisa" ? "BilISA CPU" : "SoftISA CPU";

  if (s.regs) {
    $("acc").textContent = "0x" + s.regs.acc.toString(16).padStart(2, "0");
    $("pc").textContent = s.regs.pc;
    $("caps").textContent = s.regs.caps;
    $("cycles").textContent = String(s.regs.cycles);
    const xStrip = $("bil-x");
    if (s.regs.x && s.regs.x.length > 0) {
      const xs = s.regs.x;
      const head = xs
        .slice(0, 8)
        .map((v, i) => `x${i}=0x${(v >>> 0).toString(16)}`)
        .join("  ");
      const x1 =
        xs[1] !== undefined
          ? ` · x1 (acc lo)=0x${(xs[1] >>> 0).toString(16)}`
          : "";
      xStrip.textContent = head + x1;
      xStrip.hidden = false;
    } else {
      xStrip.textContent = "";
      xStrip.hidden = true;
    }
  } else {
    $("acc").textContent = "—";
    $("pc").textContent = "—";
    $("caps").textContent = "—";
    $("cycles").textContent = "—";
    const xStrip = $("bil-x");
    xStrip.textContent = "";
    xStrip.hidden = true;
  }

  $("next").textContent = s.next
    ? `${s.next.text}  [${s.next.raw_hex}]`
    : "—";

  $("mem").textContent = s.mem_hex || "(empty)";
  $("out").textContent = s.out_hex || "(empty)";

  $("d-code").textContent = shortHex(s.digests?.code);
  $("d-out").textContent = shortHex(s.digests?.out);
  $("d-pol").textContent = shortHex(s.digests?.policy);
  $("d-art").textContent = shortHex(s.digests?.artifact);
  $("decision").textContent = s.decision
    ? s.decision + (s.reject_reason ? ` (${s.reject_reason})` : "")
    : "—";

  const tl = $("timeline");
  tl.innerHTML = "";
  (s.timeline || []).slice().reverse().forEach((e) => {
    const li = document.createElement("li");
    li.innerHTML = `<span class="kind ${e.kind}">${e.kind}</span>${e.detail}`;
    tl.appendChild(li);
  });

  const os = $("osops");
  os.innerHTML = "";
  (s.os_ops || []).forEach((line) => {
    const li = document.createElement("li");
    li.textContent = line;
    os.appendChild(li);
  });

  const jobs = $("jobs");
  const sel = $("job");
  const prev = sel.value;
  jobs.innerHTML = "";
  sel.innerHTML = "";
  (s.jobs || []).forEach((j) => {
    const li = document.createElement("li");
    li.textContent = `${j.id} ${j.name}  ${shortHex(j.image_digest)}`;
    jobs.appendChild(li);
    const opt = document.createElement("option");
    opt.value = j.name;
    opt.textContent = j.name;
    sel.appendChild(opt);
  });
  if (s.job) sel.value = s.job;
  else if (prev) sel.value = prev;

  const at = $("attest");
  at.innerHTML = "";
  (s.attest || []).forEach((r) => {
    const li = document.createElement("li");
    li.textContent = `${r.decision} art=${shortHex(r.artifact)}`;
    at.appendChild(li);
  });

  if (s.budget) {
    $("budget").textContent =
      `max_cycles=${s.budget.max_cycles}\nmax_out=${s.budget.max_out_bytes}\nmax_mem_pages=${s.budget.max_mem_pages}\ncode_len=${s.code_len}`;
  } else {
    $("budget").textContent = "(load a job)";
  }

  const canStep = phase === "loaded";
  const canDispose = phase === "halted";
  const canRatify = phase === "disposed";
  $("btn-step").disabled = !canStep;
  $("btn-run").disabled = !canStep;
  $("btn-dispose").disabled = !canDispose;
  $("btn-ratify").disabled = !canRatify;
}

async function refresh() {
  const s = await api("/api/state");
  render(s);
}

async function act(fn) {
  setErr("");
  try {
    const s = await fn();
    render(s);
  } catch (e) {
    setErr(String(e.message || e));
    try { await refresh(); } catch (_) {}
  }
}

$("btn-load").onclick = () =>
  act(() =>
    api("/api/load", {
      method: "POST",
      body: JSON.stringify({ job: $("job").value || "policy" }),
    })
  );

$("btn-step").onclick = () =>
  act(() => api("/api/step", { method: "POST", body: "{}" }));

$("btn-run").onclick = () =>
  act(() =>
    api("/api/run", {
      method: "POST",
      body: JSON.stringify({ max_steps: 10000 }),
    })
  );

$("btn-dispose").onclick = () =>
  act(() => api("/api/dispose", { method: "POST", body: "{}" }));

$("btn-ratify").onclick = () =>
  act(() => api("/api/ratify", { method: "POST", body: "{}" }));

$("btn-reset").onclick = () =>
  act(() => api("/api/reset", { method: "POST", body: "{}" }));

refresh().catch((e) => setErr(String(e.message || e)));
