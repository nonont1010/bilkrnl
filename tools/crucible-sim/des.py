"""Discrete-event simulation: arrive -> claim clean group -> load (one host link) ->
run (runner) -> constant-window scrub (scrubber) -> ratify and free the group."""
import heapq
import math
import random
from collections import deque

from model import times

FREE, LOADING, LOADED, RUNNING, DIRTY, SCRUBBING = "free loading loaded running dirty scrubbing".split()
NEXT = {FREE: LOADING, LOADING: LOADED, LOADED: RUNNING, RUNNING: DIRTY, DIRTY: SCRUBBING, SCRUBBING: FREE}


class SafetyError(RuntimeError):
    pass


def run_time_sampler(dist, mean, rng, sigma=1.0, long_frac=0.1, long_ratio=10.0, trace=None, scale=1.0):
    """Return a function giving run times in seconds; all built-ins keep the given mean.
    Trace values are µs at 1 GHz (like tRunUs), replayed in order, multiplied by scale."""
    if dist == "fixed":
        return lambda: mean
    if dist == "exponential":
        return lambda: rng.expovariate(1 / mean)
    if dist == "lognormal":
        mu = math.log(mean) - sigma**2 / 2
        return lambda: rng.lognormvariate(mu, sigma)
    if dist == "bimodal":
        if not (0 <= long_frac <= 1 and long_ratio > 0):
            raise ValueError("bimodal needs 0 <= long_frac <= 1 and long_ratio > 0")
        short = mean / (1 - long_frac + long_frac * long_ratio)
        return lambda: short * long_ratio if rng.random() < long_frac else short
    if dist == "trace":
        if not trace or any(not (v > 0 and math.isfinite(v)) for v in trace):
            raise ValueError("trace must be a non-empty list of positive µs values")
        state = [0]

        def next_value():
            v = trace[state[0] % len(trace)]
            state[0] += 1
            return v * 1e-6 * scale
        return next_value
    raise ValueError(f"unknown run-time distribution {dist!r}")


def percentile(ordered, q):
    pos = (len(ordered) - 1) * q / 100
    lo = int(pos)
    hi = min(lo + 1, len(ordered) - 1)
    return ordered[lo] + (ordered[hi] - ordered[lo]) * (pos - lo)


def simulate(params=None, jobs=20000, seed=1, dist="fixed", arrivals="closed", population=None,
             rate=None, warmup=0.1, log=None, **dist_args):
    """Run until `jobs` jobs have arrived; measure from the warm-up completion to the last arrival.

    arrivals="closed": `population` clients, each resubmitting when its job ratifies.
    arrivals="poisson": `rate` jobs/s.
    `log`, if a list, receives (time, state, group, job) for every group transition."""
    t = times(params or {})
    p, k, runners, scrubbers = t["p"], t["p"]["groups"], t["runners"], t["p"]["scrubbers"]
    limit = 1 if p["concurrency"] == "single" else runners
    if population is None:
        population = 4 * k
    if arrivals == "poisson" and not (rate and rate > 0):
        raise ValueError("poisson arrivals need rate > 0 (jobs/s)")
    if arrivals not in ("closed", "poisson"):
        raise ValueError(f"unknown arrival process {arrivals!r}")
    if jobs < 1 or population < 1:
        raise ValueError("jobs and population must be positive")

    rng = random.Random(seed)
    arrival_rng = random.Random(f"{seed}/arrivals")
    sample = run_time_sampler(dist, t["tRun"], rng, scale=p["tilesPerJob"] / t["jobTiles"] / p["clockGHz"], **dist_args)

    events, seq = [], 0

    def push(when, kind, arg=None):
        nonlocal seq
        heapq.heappush(events, (when, seq, kind, arg))
        seq += 1

    state = [FREE] * k
    owner = [None] * k
    free = deque(range(k))
    waiting, link_q, run_q, scrub_q = deque(), deque(), deque(), deque()
    arrived_at, run_len = {}, {}
    now = 0.0
    link_busy = False
    running = scrubbing = peak_scrubs = peak_running = submitted = done = 0
    integrals = dict.fromkeys(("run", "scrub", "link", "waiting", "runQueue", "scrubQueue"), 0.0)
    max_waiting = 0
    start = end = None  # (time, integrals snapshot)
    latencies = []
    warm = min(max(int(jobs * warmup), 2 * k), jobs - 1)

    def move(g, new, job):
        if NEXT[state[g]] != new or (new != LOADING and owner[g] != job):
            raise SafetyError(f"group {g}: illegal {state[g]} -> {new} for job {job} (owner {owner[g]})")
        state[g] = new
        owner[g] = None if new == FREE else job
        if log is not None:
            log.append((now, new, g, job))

    def submit(when):
        nonlocal submitted
        if submitted < jobs:
            push(when, "arrive", submitted)
            submitted += 1

    if arrivals == "closed":
        for _ in range(population):
            submit(0.0)
    else:
        submit(arrival_rng.expovariate(rate))
    arrived = 0

    while events:
        when, _, kind, arg = heapq.heappop(events)
        dt = when - now
        for key, level in (("run", running), ("scrub", scrubbing), ("link", link_busy),
                           ("waiting", len(waiting)), ("runQueue", len(run_q)), ("scrubQueue", len(scrub_q))):
            integrals[key] += level * dt
        now = when

        if kind == "arrive":
            arrived += 1
            arrived_at[arg] = now
            waiting.append(arg)
            if arrivals == "poisson":
                submit(now + arrival_rng.expovariate(rate))
        elif kind == "loaded":
            link_busy = False
            move(arg[0], LOADED, arg[1])
            run_q.append(arg)
        elif kind == "ran":
            running -= 1
            move(arg[0], DIRTY, arg[1])
            scrub_q.append(arg)
        elif kind == "scrubbed":
            g, job = arg
            scrubbing -= 1
            move(g, FREE, job)
            free.append(g)
            done += 1
            born = arrived_at.pop(job)
            if start is not None and end is None:
                latencies.append(now - born)
            if done == warm and end is None:
                start = (now, dict(integrals), done)
            if arrivals == "closed":
                submit(now)

        while waiting and free:
            g, job = free.popleft(), waiting.popleft()
            move(g, LOADING, job)
            link_q.append((g, job))
        if link_q and not link_busy:
            link_busy = True
            push(now + t["tLoad"], "loaded", link_q.popleft())
        while run_q and running < runners:
            g, job = run_q.popleft()
            move(g, RUNNING, job)
            running += 1
            peak_running = max(peak_running, running)
            if running > limit:
                raise SafetyError(f"{running} jobs running, limit {limit}")
            push(now + sample(), "ran", (g, job))
        while scrub_q and scrubbing < scrubbers:
            g, job = scrub_q.popleft()
            move(g, SCRUBBING, job)
            scrubbing += 1
            peak_scrubs = max(peak_scrubs, scrubbing)
            push(now + t["tScrub"], "scrubbed", (g, job))
        max_waiting = max(max_waiting, len(waiting))

        # The window closes at the last arrival, so the drain tail is not measured.
        if end is None and arrived == jobs and kind == "arrive":
            end = (now, dict(integrals), done)

    if start is None or end is None or end[0] <= start[0] or not latencies:
        raise ValueError("measurement window is empty: raise --jobs (or the arrival rate overloads the system)")
    span = end[0] - start[0]
    mean = {key: (end[1][key] - start[1][key]) / span for key in integrals}
    latencies.sort()
    return {
        "throughput": (end[2] - start[2]) / span,
        "utilisation": mean["run"] / runners,
        "fabricUtilisation": mean["run"] * t["jobTiles"] / p["tiles"],
        "hostLinkBusy": mean["link"],
        "scrubberBusy": mean["scrub"] / scrubbers,
        "latencyP50Us": percentile(latencies, 50) * 1e6,
        "latencyP95Us": percentile(latencies, 95) * 1e6,
        "latencyP99Us": percentile(latencies, 99) * 1e6,
        "queueMean": mean["waiting"], "queueMax": max_waiting,
        "runQueueMean": mean["runQueue"], "scrubQueueMean": mean["scrubQueue"],
        "peakScrubs": peak_scrubs, "peakRunning": peak_running,
        "completed": done, "simSeconds": now,
    }
