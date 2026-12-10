import contextlib
import csv
import io
import os
import sys
import unittest
from pathlib import Path

sys.dont_write_bytecode = True
os.environ["PYTHONDONTWRITEBYTECODE"] = "1"  # for multiprocessing workers
sys.path.insert(0, str(Path(__file__).resolve().parent))

import des  # noqa: E402
import model  # noqa: E402
import sim  # noqa: E402

# One configuration per analytic bottleneck.
BOTTLENECKS = {
    "compute": {"scrubBpc": 3072, "macsPerByte": 125000},
    "scrub": {},
    "chambers": {"concurrency": "per-tile", "groups": 2, "scrubbers": 2, "scrubBpc": 64},
    "host-link": {"jobMiB": 8, "macsPerByte": 31.25, "scrubBpc": 8192, "hostGBs": 16},
}


def run(argv):
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = sim.main(argv)
    return code, out.getvalue(), err.getvalue()


class ModelTest(unittest.TestCase):
    def test_defaults_by_hand(self):
        r = model.evaluate()
        self.assertEqual(r["groupMiB"], 12)
        self.assertAlmostEqual(r["scrubUs"], 196.608)
        self.assertAlmostEqual(r["loadUs"], 16.384)
        self.assertAlmostEqual(r["latencyUs"], 262.992)
        self.assertEqual(r["bottleneck"], "scrub")
        self.assertAlmostEqual(r["throughput"], 1 / 196.608e-6)
        self.assertAlmostEqual(r["dieArea"], 224 + 96 + 16 + 0.1 + 64)
        self.assertEqual((r["runners"], r["bpc"], r["crosspoints"]), (1, 64, 8))
        self.assertEqual(set(model.METRICS) - set(r), set())

    def test_thermal_fixed_point(self):
        r = model.evaluate()
        self.assertAlmostEqual(r["tjC"], 35 + 0.2 * r["power"], places=6)

    def test_runaway_clamps_and_flags(self):
        r = model.evaluate({"cooling": "passive", "tiles": 64, "sramMiB": 512, "clockGHz": 2, "ambientC": 60})
        self.assertTrue(r["runaway"])
        self.assertEqual(r["tjC"], 200)
        self.assertIn("junction over 105 °C", r["flags"])
        self.assertFalse(r["feasible"])

    def test_bottlenecks(self):
        for name, params in BOTTLENECKS.items():
            self.assertEqual(model.evaluate(params)["bottleneck"], name)

    def test_flags_and_note(self):
        r = model.evaluate({"concurrency": "per-tile"})
        self.assertEqual(r["flags"], [model.NOTE_PER_TILE])
        self.assertTrue(r["feasible"])
        self.assertFalse(model.evaluate({"jobMiB": 64})["feasible"])
        self.assertEqual(model.evaluate({"groups": 1})["crosspoints"], 0)

    def test_peak_never_below_average(self):
        import random
        rng = random.Random(7)
        for _ in range(500):
            r = model.evaluate(sim.random_params(rng))
            self.assertGreaterEqual(r["peakPower"], r["power"] - 1e-9)


class DesTest(unittest.TestCase):
    def test_fixed_closed_loop_reaches_bound(self):
        for name, params in BOTTLENECKS.items():
            with self.subTest(name):
                bound = model.evaluate(params)["throughput"]
                r = des.simulate(params, jobs=20000)
                self.assertAlmostEqual(r["throughput"] / bound, 1, delta=0.003)

    def test_bound_reached_with_unequal_multiserver_stages(self):
        params = {"concurrency": "per-tile", "groups": 7, "tiles": 3, "scrubbers": 2, "scrubBpc": 128}
        r = des.simulate(params, jobs=30000)
        self.assertAlmostEqual(r["throughput"] / model.evaluate(params)["throughput"], 1, delta=0.003)

    def test_variance_does_not_beat_bound(self):
        params = {"concurrency": "per-tile", "scrubBpc": 3072, "scrubbers": 2}
        bound = model.evaluate(params)["throughput"]
        for dist in ("exponential", "lognormal", "bimodal"):
            r = des.simulate(params, jobs=20000, dist=dist)
            self.assertLess(r["throughput"], bound * 1.03, dist)

    def check_log(self, log, groups, runner_limit, scrubber_limit):
        """Re-check safety from the transition log alone."""
        order = ["loading", "loaded", "running", "dirty", "scrubbing", "free"]
        position, owner, running, scrubbing = {}, {}, 0, 0
        for _, state, g, job in log:
            self.assertEqual(state, order[position.get(g, -1) + 1 if position.get(g, -1) < 5 else 0])
            if state == "loading":
                owner[g] = job
            self.assertEqual(owner[g], job)
            position[g] = order.index(state)
            running += (state == "running") - (state == "dirty")
            scrubbing += (state == "scrubbing") - (state == "free")
            self.assertLessEqual(running, runner_limit)
            self.assertLessEqual(scrubbing, scrubber_limit)
        self.assertLessEqual(len(position), groups)

    def test_safety_single_and_per_tile(self):
        for concurrency, limit in (("single", 1), ("per-tile", 8)):
            log = []
            r = des.simulate({"concurrency": concurrency, "scrubbers": 3, "scrubBpc": 8192}, jobs=3000,
                             dist="lognormal", log=log)
            self.check_log(log, 8, limit, 3)
            self.assertLessEqual(r["peakRunning"], limit)
            self.assertLessEqual(r["peakScrubs"], 3)

    def test_seeded(self):
        kw = dict(jobs=3000, dist="exponential", arrivals="poisson", rate=3000)
        self.assertEqual(des.simulate(seed=5, **kw), des.simulate(seed=5, **kw))
        self.assertNotEqual(des.simulate(seed=5, **kw), des.simulate(seed=6, **kw))

    def test_light_poisson_latency_is_unloaded_latency(self):
        r = des.simulate(jobs=3000, arrivals="poisson", rate=10)
        self.assertAlmostEqual(r["latencyP50Us"], model.evaluate()["latencyUs"], places=3)
        self.assertAlmostEqual(r["throughput"], 10, delta=0.6)

    def test_distribution_means(self):
        import random
        for dist in ("exponential", "lognormal", "bimodal"):
            sample = des.run_time_sampler(dist, 2.0, random.Random(1))
            self.assertAlmostEqual(sum(sample() for _ in range(200000)) / 200000, 2.0, delta=0.05, msg=dist)

    def test_trace_replay_scales_with_clock(self):
        r = des.simulate({"clockGHz": 2.0, "scrubBpc": 3072}, jobs=2000, dist="trace", trace=[400.0, 600.0])
        self.assertAlmostEqual(r["throughput"], 1 / 250e-6, delta=10)

    def test_bad_input(self):
        for kw in ({"arrivals": "poisson"}, {"dist": "trace", "trace": [0]}, {"dist": "nope"}, {"jobs": 0}):
            with self.assertRaises(ValueError):
                des.simulate(**kw)


class ExploreTest(unittest.TestCase):
    def test_eval_cli_and_errors(self):
        self.assertEqual(run(["eval", "--set", "groups=4"])[0], 0)
        for bad in ("groups=0", "groups=2.5", "nope=1", "tiles"):
            self.assertEqual(run(["eval", "--set", bad])[0], 2, bad)

    def test_sweep_parallel_matches_serial(self):
        argv = ["sweep", "--vary", "groups=1:4:1", "--vary", "scrubBpc=64,512"]
        code, serial, _ = run(argv)
        self.assertEqual(code, 0)
        self.assertEqual(len(list(csv.DictReader(io.StringIO(serial)))), 8)
        self.assertEqual(run(argv + ["--processes", "4"])[1], serial)

    def test_pareto_is_non_dominated(self):
        axes = {"groups": [1, 4, 8], "tiles": [4, 16], "scrubBpc": [64, 1024], "concurrency": ["single", "per-tile"]}
        objectives = ["throughput", "power", "dieArea"]
        front, _, _ = sim.optimise(axes, {}, objectives)
        every = [r for r in sim.sweep(axes, {}) if r["feasible"]]

        def dominates(a, b):
            va, vb = [(-r["throughput"], r["power"], r["dieArea"]) for r in (a, b)]
            return va != vb and all(x <= y for x, y in zip(va, vb))
        self.assertTrue(front)
        for f in front:
            self.assertFalse(any(dominates(o, f) for o in every))
        for o in every:
            self.assertTrue(any(f is o or dominates(f, o) or
                                all(f[k] == o[k] for k in objectives) for f in front))

    def test_sensitivity(self):
        designs = [{"scrubBpc": 64}, {"scrubBpc": 1024}]
        rep = sim.sensitivity({}, designs, "power", samples=50)
        swings = [r["swing"] for r in rep["tornado"]]
        self.assertEqual(swings, sorted(swings, reverse=True))
        self.assertEqual({r["coefficient"] for r in rep["tornado"]}, set(model.COEFFS))
        self.assertAlmostEqual(sum(rep["monteCarlo"]["winShare"].values()), 1)

    def test_parity_skips_without_js(self):
        self.assertIsNone(sim.parity(js_path="/nonexistent.js"))

    def test_parity_with_js(self):
        bad = sim.parity(samples=300)
        if bad is None:
            self.skipTest("node or crucible-model.js absent")
        self.assertEqual(bad[:3], [])


if __name__ == "__main__":
    unittest.main()
