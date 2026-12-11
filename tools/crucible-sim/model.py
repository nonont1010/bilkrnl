"""Analytic model of docs/research/2026-12-09-crucible-design-space-model.md (sections 1-3)."""
import math

# key: (default, type, min, max, choices)
PARAMS = {
    "node": (5, "choice", None, None, (7, 5, 3)),
    "clockGHz": (1.0, "float", 0.1, 2.0, None),
    "sramMiB": (160, "float", 16, 512, None),
    "roFraction": (0.4, "float", 0.0, 0.8, None),
    "groups": (8, "int", 1, 16, None),
    "tiles": (16, "int", 1, 64, None),
    "tilesPerJob": (16, "int", 1, 64, None),
    "concurrency": ("single", "choice", None, None, ("single", "per-tile")),
    "scrubBpc": (64, "choice", None, None, (64, 128, 256, 512, 1024, 3072, 8192)),
    "scrubbers": (1, "int", 1, 8, None),
    "macsPerByte": (12500.0, "float", 1, 1e7, None),
    "arrayUtil": (1.0, "float", 0.05, 1.0, None),
    "jobMiB": (1.0, "float", 0.0625, 64, None),
    "hostGBs": (64.0, "float", 16, 256, None),
    "cooling": ("air", "choice", None, None, ("passive", "air", "coldplate")),
    "ambientC": (35.0, "float", 15, 60, None),
    "powerBudgetW": (300.0, "float", 25, 700, None),
}
DEFAULTS = {k: v[0] for k, v in PARAMS.items()}

NODES = {  # sramMm2PerMiB, logicScale, energyScale, leakScale
    7: (1.7, 1.6, 1.35, 0.9),
    5: (1.4, 1.0, 1.0, 1.0),
    3: (1.3, 0.65, 0.75, 1.15),
}

# Assumed coefficients, exposed so that sensitivity can perturb them.
COEFFS = {
    # energies
    "tileW": 6.5, "sramPJPerByte": 1.0, "scrubPJPerWord": 10.0, "clockTreeWPerMm2": 0.08,
    # area (sramAreaScale / logicAreaScale multiply the node table)
    "sramAreaScale": 1.0, "logicAreaScale": 1.0, "tileMm2": 6.0, "crossbarMm2": 0.25,
    "scrubBaseMm2": 0.1, "scrubWidthMm2": 0.4, "ioMm2": 64.0,
    # leakage
    "leakSramWPerMiB": 0.015, "leakLogicWPerMm2": 0.05,
    # heat
    "thetaPassive": 1.0, "thetaAir": 0.2, "thetaColdplate": 0.08,
}

# key: better
METRICS = {
    "dieArea": "low", "power": "low", "peakPower": "low", "tjC": "low", "hotspotC": "low",
    "powerDensity": "low", "latencyUs": "low", "scrubUs": "low", "loadUs": "low", "runUs": "low",
    "throughput": "high", "utilisation": "high", "tops": "high", "topsPerW": "high",
    "topsPerMm2": "high", "energyPerJobMJ": "low", "sramTax": "low", "groupMiB": "high",
    "crosspoints": "low",
}

NOTE_PER_TILE = "needs a per-tile mutex (not in the current spec)"


def coerce(key, text):
    """Parse and range-check one input given as a string."""
    if key not in PARAMS:
        raise ValueError(f"unknown input {key!r} (known: {', '.join(PARAMS)})")
    _, kind, lo, hi, choices = PARAMS[key]
    if kind == "choice":
        for c in choices:
            if str(c) == str(text):
                return c
        raise ValueError(f"{key} must be one of {', '.join(map(str, choices))}, got {text!r}")
    value = float(text)
    if not (lo <= value <= hi):
        raise ValueError(f"{key} must be in [{lo}, {hi}], got {text!r}")
    if kind == "int":
        if value != int(value):
            raise ValueError(f"{key} must be an integer, got {text!r}")
        return int(value)
    return value


def times(params):
    """Organisation and stage times (seconds); shared by the analytic model and the DES."""
    p = {**DEFAULTS, **params}
    dyn = p["sramMiB"] * (1 - p["roFraction"])
    group = dyn / p["groups"]
    job_tiles = min(p["tilesPerJob"], p["tiles"])
    runners = 1 if p["concurrency"] == "single" else max(1, min(p["tiles"] // job_tiles, p["groups"]))
    bpc = min(p["scrubBpc"], group * 256)
    return {
        "p": p, "jobTiles": job_tiles, "groupMiB": group, "runners": runners, "bpc": bpc,
        "tScrub": group * 2**20 / bpc / (p["clockGHz"] * 1e9),
        # each 128x128 tile does 16384 MACs per clock
        "tRun": p["macsPerByte"] * p["jobMiB"] * 2**20 / (job_tiles * 16384 * p["clockGHz"] * 1e9 * p["arrayUtil"]),
        "tLoad": p["jobMiB"] * 2**20 / (p["hostGBs"] * 1e9),
    }


def solve_tj(ambient, theta, power_at):
    """Fixed point T = ambient + theta*power(T). Returns (T, runaway)."""
    t = ambient
    for _ in range(1000):
        nxt = ambient + theta * power_at(t)
        if nxt > 200:
            return 200.0, True
        if abs(nxt - t) < 1e-6:
            return nxt, False
        t = nxt
    return 200.0, True


def evaluate(params=None, coeffs=None):
    c = COEFFS if coeffs is None else {**COEFFS, **coeffs}
    t = times(params or {})
    p, group, runners, bpc = t["p"], t["groupMiB"], t["runners"], t["bpc"]
    t_scrub, t_run, t_load = t["tScrub"], t["tRun"], t["tLoad"]
    sram_per_mib, logic, energy, leak = NODES[p["node"]]
    sram_per_mib *= c["sramAreaScale"]
    logic *= c["logicAreaScale"]
    clk, tiles, groups, scrubbers = p["clockGHz"], p["tiles"], p["groups"], p["scrubbers"]
    volt = 0.55 + 0.2 * clk
    e = energy * (volt / 0.75) ** 2

    # Order matters: ties go to the first bound listed.
    bounds = (
        ("compute", runners / t_run),
        ("scrub", scrubbers / t_scrub),
        ("chambers", groups / (t_load + t_run + t_scrub)),
        ("host-link", 1 / t_load),
    )
    bottleneck, tp = min(bounds, key=lambda b: b[1])
    util = tp * t_run / runners
    busy_tiles = tp * t_run * t["jobTiles"]
    fabric = busy_tiles / tiles

    area = {
        "sram": p["sramMiB"] * sram_per_mib,
        "compute": c["tileMm2"] * logic * tiles,
        "crossbar": c["crossbarMm2"] * groups**2 * logic if groups > 1 else 0.0,
        "scrub": scrubbers * (c["scrubBaseMm2"] + c["scrubWidthMm2"] * max(0, bpc - 64) / 3008) * logic,
        "io": c["ioMm2"],
    }
    die = sum(area.values())

    word_j = c["scrubPJPerWord"] * 1e-12 * e
    dyn = {
        "computeDyn": tiles * c["tileW"] * e * clk * fabric,
        "sramDyn": busy_tiles * p["arrayUtil"] * clk * 1e9 * 256 * e * c["sramPJPerByte"] * 1e-12,
        "scrubDyn": tp * (group * 2**20 / 8) * word_j,
        "clockTree": c["clockTreeWPerMm2"] * (area["compute"] + area["crossbar"]) / NODES[p["node"]][1] * e * clk,
    }
    dyn_w = sum(dyn.values())
    leak_ref = (c["leakSramWPerMiB"] * p["sramMiB"] + c["leakLogicWPerMm2"] * (
        area["compute"] + area["crossbar"] + area["scrub"] + area["io"])) * leak * (volt / 0.75)

    def leakage(temp):
        return leak_ref * 2 ** ((temp - 60) / 30)

    theta = c["theta" + p["cooling"].capitalize()]
    tj, runaway = solve_tj(p["ambientC"], theta, lambda temp: dyn_w + leakage(temp))
    dyn["leakage"] = leakage(tj)
    power = sum(dyn.values())
    peak = power - dyn["scrubDyn"] + min(scrubbers, groups) * bpc / 8 * word_j * clk * 1e9

    tops = tiles * 32.768 * clk * fabric * p["arrayUtil"]

    flags = []
    if p["jobMiB"] > group:
        flags.append("job does not fit in a chamber group")
    if die > 858:
        flags.append("die exceeds reticle limit (858 mm²)")
    if power > p["powerBudgetW"]:
        flags.append("over power budget")
    if peak > 1.5 * p["powerBudgetW"]:
        flags.append("scrub peak exceeds 1.5× power budget")
    if tj > 105 or runaway:
        flags.append("junction over 105 °C")
    feasible = not flags
    if p["concurrency"] == "per-tile":
        flags.append(NOTE_PER_TILE)

    return {
        "dieArea": die, "power": power, "peakPower": peak, "tjC": tj,
        "hotspotC": tj + 15 * c["tileW"] * e * clk / (c["tileMm2"] * logic),
        "powerDensity": power / die,
        "latencyUs": (t_load + t_run + t_scrub) * 1e6,
        "scrubUs": t_scrub * 1e6, "loadUs": t_load * 1e6, "runUs": t_run * 1e6,
        "throughput": tp, "utilisation": util, "fabricUtilisation": fabric, "tops": tops,
        "topsPerW": tops / power, "topsPerMm2": tops / die,
        "energyPerJobMJ": power / tp * 1000,
        "sramTax": min(1, tp * t_scrub / groups),
        "groupMiB": group,
        "crosspoints": groups * runners if groups > 1 else 0,
        "areaBreakdown": area, "powerBreakdown": dyn, "bottleneck": bottleneck,
        "flags": flags, "feasible": feasible, "runners": runners, "bpc": bpc,
        "runaway": runaway,
    }
