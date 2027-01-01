"""Validate opt-in native watchdog phase receipts from the same host tick clock."""
import re


def validate(text, ends, watchdogs, successful, require_owner_ready=False):
    """ends/watchdogs carry (generation, reported elapsed_ms); no success relaxation."""
    end_rows = re.findall(
        r"(?m)^ARMR_NATIVE_CALLBACK_TIMING event=end gen=(\d+) start_tick_ms=(\d+) guest_start_tick_ms=(\d+) guest_end_tick_ms=(\d+) end_tick_ms=(\d+) clock_ordered=([01])\r?$", text)
    watchdog_rows = re.findall(
        r"(?m)^ARMR_NATIVE_CALLBACK_TIMING event=watchdog gen=(\d+) start_tick_ms=(\d+) sampled_tick_ms=(\d+) clock_ordered=([01])\r?$", text)
    if [(r[0], max(0, int(r[4])-int(r[1]))) for r in end_rows] != [(g,int(ms)) for g,ms in ends]:
        raise RuntimeError("Missing or inconsistent callback shared-clock end receipts")
    if [(r[0], max(0, int(r[2])-int(r[1]))) for r in watchdog_rows] != [(g,int(ms)) for g,ms in watchdogs]:
        raise RuntimeError("Missing or inconsistent watchdog shared-clock sample receipts")
    for row in end_rows:
        start, guest_start, guest_end, end = map(int, row[1:5])
        ordered = start <= guest_start <= guest_end <= end
        if ordered != (row[5] == "1") or (successful and not ordered):
            raise RuntimeError("Callback shared-clock phase ordering is invalid")
    ready_rows = re.findall(
        r"(?m)^ARMR_NATIVE_CALLBACK_TIMING event=owner-ready gen=(\d+) tick_ms=(\d+)\r?$", text)
    if ready_rows or require_owner_ready:
        if [r[0] for r in ready_rows] != [r[0] for r in end_rows]:
            raise RuntimeError("Missing or inconsistent owner-ready callback timing receipts")
        if successful:
            for r, end_row in zip(ready_rows, end_rows):
                if not int(end_row[3]) <= int(r[1]) <= int(end_row[4]):
                    raise RuntimeError("Owner-ready phase not between guest return and watch completion")
    for row in watchdog_rows:
        if (int(row[1]) <= int(row[2])) != (row[3] == "1"):
            raise RuntimeError("Watchdog shared-clock sample ordering is inconsistent")
    if successful and (not end_rows or watchdog_rows):
        raise RuntimeError("Successful native run lacks clean shared-clock evidence")
    return end_rows, watchdog_rows
