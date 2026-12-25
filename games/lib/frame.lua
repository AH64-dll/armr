-- games/lib/frame.lua — generic host-driven frame loop.
--
-- A real guest title loop races init, so the host drives one frame per
-- tick: call the app's draw entry, present, pump the window queue, dispatch
-- input, drain queued callbacks, then wait for the next frame slot. Everything
-- per-game is a callback the caller supplies.
--
-- Pacing: the loop targets one frame every tick_ms. It sleeps only for what
-- is left of the slot, so a slow frame (PvZ takes about 125 ms) no longer
-- pays an extra fixed 16 ms on top. Set ARMR_FRAME_PACING_FIXED=1 to get the
-- old behavior back (always sleep tick_ms after each frame).

local M = {}

-- opts:
--   draw()        -> truthy to continue, falsy to fail out
--   on_events(ev) -> optional input dispatch (ev.pointers / ev.keys)
--   drain()       -> optional queued-callback delivery
--   on_tick(n)    -> optional per-frame hook (frame counter / telemetry)
--   present_tag   -> armr.present tag (default "frame")
--   tick_ms       -> frame slot length in ms (default 16, about 60 fps)
--   timeout_s     -> cap (default ARMR_RENDER_TIMEOUT env or 600)
--   log           -> optional io sink for frame/close lines
-- Returns "closed" | "timeout" | "error" | "stopped".
function M.run(opts)
    local log = opts.log or function(s) io.write(s .. "\n"); io.flush() end
    local timeout_s = opts.timeout_s or armr.env_int("ARMR_RENDER_TIMEOUT", 600)
    local start = armr.now_ms()
    local tick_ms = opts.tick_ms or 16
    local fixed_sleep = armr.env_int("ARMR_FRAME_PACING_FIXED", 0) ~= 0
    local next_slot = start
    local frames = 0
    while not armr.stop_requested() do
        if not opts.draw() then return "error", frames end
        frames = frames + 1
        if opts.on_tick then opts.on_tick(frames) end
        armr.present(opts.present_tag or "frame")
        local ev = armr.pump()
        if ev.close then
            log("ISOMR_INPUT window-close-requested")
            return "closed", frames
        end
        if opts.on_events then opts.on_events(ev) end
        if opts.drain then opts.drain() end
        if (armr.now_ms() - start) / 1000 >= timeout_s then
            return "timeout", frames
        end
        if fixed_sleep then
            armr.sleep(tick_ms)
        else
            next_slot = next_slot + tick_ms
            local now = armr.now_ms()
            if next_slot > now then
                armr.sleep(next_slot - now)
            else
                -- Behind schedule: start the next frame now and do not try
                -- to catch up with a burst of frames. sleep(0) still releases
                -- the script lock so other script threads get a turn.
                next_slot = now
                armr.sleep(0)
            end
        end
    end
    return "stopped", frames
end

return M
