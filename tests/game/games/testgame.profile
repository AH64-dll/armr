# ARMR's own test game (tests/game/src). Not in games/, so the launcher does
# not list it; tests/game/run.sh starts the host from tests/game.
id = testgame
name = ARMR test game
driver = unity
payload_dir = build/payload
data_dir = build/data
root_lib = lib/arm64-v8a/libarmrtest.so
package_name = dev.armr.testgame
package_version = 1.0
render_timeout = 60
# This project-owned game was run in both layouts; either remains selectable.
heap_layout = compact
# This owned workload does not require the 32 GiB commercial default.
heap_capacity_mib = 512
