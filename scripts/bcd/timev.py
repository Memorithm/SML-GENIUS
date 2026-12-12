#!/usr/bin/env python3
"""Portable stand-in for `/usr/bin/time -v -o FILE CMD...`.

Used by scripts/bcd/timev.sh when GNU time is not installed (for example on
the disposable private CI VMs). Writes the GNU `-v` lines that the BCD audits
read, in the same format, and exits with the command's status. Peak RSS comes
from getrusage(RUSAGE_CHILDREN), which on Linux reports kilobytes.
"""
import os
import resource
import subprocess
import sys
import time


def main() -> int:
    if len(sys.argv) < 3:
        print("usage: timev.py OUTFILE CMD [ARGS...]", file=sys.stderr)
        return 2
    out, cmd = sys.argv[1], sys.argv[2:]
    start = time.monotonic()
    status = subprocess.call(cmd)
    wall = time.monotonic() - start
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    minutes, seconds = divmod(wall, 60)
    shown = status if status >= 0 else 128 - status
    with open(out, "w", encoding="utf-8") as stream:
        stream.write(f'\tCommand being timed: "{" ".join(cmd)}"\n')
        stream.write(f"\tUser time (seconds): {usage.ru_utime:.2f}\n")
        stream.write(f"\tSystem time (seconds): {usage.ru_stime:.2f}\n")
        stream.write(f"\tElapsed (wall clock) time (h:mm:ss or m:ss): {int(minutes)}:{seconds:05.2f}\n")
        stream.write(f"\tMaximum resident set size (kbytes): {usage.ru_maxrss}\n")
        stream.write(f"\tMajor (requiring I/O) page faults: {usage.ru_majflt}\n")
        stream.write(f"\tMinor (reclaiming a frame) page faults: {usage.ru_minflt}\n")
        stream.write(f"\tVoluntary context switches: {usage.ru_nvcsw}\n")
        stream.write(f"\tInvoluntary context switches: {usage.ru_nivcsw}\n")
        stream.write(f"\tPage size (bytes): {os.sysconf('SC_PAGE_SIZE')}\n")
        stream.write(f"\tExit status: {shown}\n")
        stream.write("\tMeasured by: scripts/bcd/timev.py (GNU time unavailable)\n")
    return shown


if __name__ == "__main__":
    sys.exit(main())
