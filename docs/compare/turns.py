"""Measures programs on a computer that has other work to do as well.

- A program is measured by the processor time of its own process, with all its threads, and not by the clock. So it does
  not matter how long it had to wait for others.
- The programs take turns, in a new random order each round, so that a busy minute meets all of them.
- A round in which other programs kept the processors busy above a limit is thrown away and repeated, up to an end. Even a
  program that never waits is slower then, because others use the same memory and the same cores.
- Where a computer has fast and slow cores, everything runs on the fast ones.
"""
import ctypes, functools, os, random, statistics, subprocess, sys, time

WINDOWS = os.name == "nt"

if WINDOWS:
    from ctypes import wintypes
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.GetCurrentProcess.restype = kernel.GetCurrentThread.restype = wintypes.HANDLE
    for name, args in (("QueryProcessCycleTime", (wintypes.HANDLE, ctypes.c_void_p)), ("QueryThreadCycleTime", (wintypes.HANDLE, ctypes.c_void_p)),
                       ("GetSystemTimes", (ctypes.c_void_p,) * 3), ("SetProcessAffinityMask", (wintypes.HANDLE, ctypes.c_size_t)),
                       ("GetSystemCpuSetInformation", (ctypes.c_void_p, wintypes.ULONG, ctypes.c_void_p, wintypes.HANDLE, wintypes.ULONG))):
        call = getattr(kernel, name); call.argtypes, call.restype = args, wintypes.BOOL

    def cycles(ask, handle):
        """The usual processor times of Windows come in steps of 16 ms. This counter has none."""
        n = ctypes.c_ulonglong()
        if not ask(handle, ctypes.byref(n)): raise ctypes.WinError(ctypes.get_last_error())
        return n.value

    @functools.cache
    def cycles_each_ms():
        """How fast that counter runs. Somebody who has to wait sees less, never more, so the most is right."""
        def once():
            me, start = kernel.GetCurrentThread(), time.perf_counter()
            before = cycles(kernel.QueryThreadCycleTime, me)
            while (now := time.perf_counter()) - start < 0.005: pass
            return (cycles(kernel.QueryThreadCycleTime, me) - before) / ((now - start) * 1000)
        return max(once() for _ in range(60))

def fast_cores():
    """The numbers of the fastest processors, or an empty list if all are the same."""
    if WINDOWS:
        size = wintypes.ULONG()
        kernel.GetSystemCpuSetInformation(None, 0, ctypes.byref(size), None, 0)
        raw = ctypes.create_string_buffer(size.value)
        if not kernel.GetSystemCpuSetInformation(raw, size, ctypes.byref(size), None, 0): return []
        # SYSTEM_CPU_SET_INFORMATION: its size, its type, an id, the group, the processor in it, ..., how fast it is.
        found, at = [], 0
        while at < size.value:
            length = int.from_bytes(raw.raw[at:at + 4], "little")
            found.append((raw.raw[at + 18], raw.raw[at + 14])); at += length
        best = max(speed for speed, _ in found)
        return [n for speed, n in found if speed == best] if len(found) <= 64 and any(speed != best for speed, _ in found) else []
    try: text = open("/sys/devices/cpu_core/cpus").read().strip()
    except OSError: return []
    return [n for part in text.split(",") for n in range(int(part.split("-")[0]), int(part.split("-")[-1]) + 1)]

def stay_on_fast_cores():
    """For this process and all that it starts from now on. Returns how many processors there are, or 0 for all."""
    cores = fast_cores()
    if cores and WINDOWS: kernel.SetProcessAffinityMask(kernel.GetCurrentProcess(), sum(1 << n for n in cores))
    elif cores: os.sched_setaffinity(0, cores)
    return len(cores)

def busy():
    """Milliseconds that all processors together have worked, or None where nobody says."""
    if WINDOWS:
        idle, system, user = (ctypes.c_ulonglong() for _ in range(3))
        kernel.GetSystemTimes(ctypes.byref(idle), ctypes.byref(system), ctypes.byref(user))
        return (system.value + user.value - idle.value) / 10_000
    try: times = [int(n) for n in open("/proc/stat").readline().split()[1:9]]
    except OSError: return None
    return (sum(times) - times[3] - times[4]) * 1000 / os.sysconf("SC_CLK_TCK")

def measure(command):
    """Milliseconds of processor time and the output of one run."""
    with subprocess.Popen([str(c) for c in command], stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as process:
        out = process.stdout.read()
        if WINDOWS:
            process.wait(); took = cycles(kernel.QueryProcessCycleTime, int(process._handle)) / cycles_each_ms()
        else:
            _, status, used = os.wait4(process.pid, 0)
            process.returncode, took = os.waitstatus_to_exitcode(status), (used.ru_utime + used.ru_stime) * 1000
    if process.returncode: sys.exit(f"{' '.join(map(str, command))}: exit {process.returncode}\n{out.decode(errors='replace')[-2000:]}")
    return took, out

def said(times):
    """The median, the smallest, and how far the middle half of all runs lies apart, in % of the median."""
    low, middle, high = statistics.quantiles(times, n=4) if len(times) > 1 else times * 3
    return {"median": round(middle, 2), "least": round(min(times), 2), "spread": round(100 * (high - low) / middle, 1)}

def in_turns(commands, runs, limit, end=4):
    """{name: said(times)} for {name: command}, and how it went: the rounds that count, those that were above the limit and
    count all the same, and those that were thrown away. After `end` times as many rounds the calmest ones have to do."""
    rounds = []
    calm = lambda: [r for r in rounds if r[0] <= limit]
    while len(calm()) < runs and len(rounds) < runs * end:
        begun, before, times = time.perf_counter(), busy(), {}
        for name in random.sample(list(commands), len(commands)): times[name] = measure(commands[name])[0]
        took = (time.perf_counter() - begun) * 1000 * os.cpu_count()
        others = 0 if before is None else max(0, 100 * (busy() - before - sum(times.values())) / took)
        rounds.append((others, times))
    kept = sorted(rounds, key=lambda r: r[0])[:runs] if len(calm()) < runs else calm()
    how = {"rounds": len(kept), "above": sum(r[0] > limit for r in kept), "thrown": len(rounds) - len(kept), "others": round(statistics.median(r[0] for r in kept))}
    return {name: said([times[name] for _, times in kept]) for name in commands}, how

def best_third(values, most=False):
    """The middle of the best third of the rounds. This is for what only the clock can measure."""
    best = sorted(values, reverse=most)
    return statistics.median(best[:max(1, len(best) // 3)])
