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
            local now = armr.now_ms()
            local elapsed = math.max(0, now - next_slot)
            -- Keep the source library usable with older hosts and scripts
            -- that explicitly use fractional (Lua-number) frame periods.
            local delay
            if armr.frame_delay and tick_ms >= 0 and tick_ms == math.floor(tick_ms) then
                delay = armr.frame_delay(tick_ms, elapsed)
            else
                delay = math.max(0, tick_ms - elapsed)
            end
            next_slot = now + delay
            -- Even a zero-length sleep releases the shared script lock.
            armr.sleep(delay)
        end
    end
    return "stopped", frames
end

return M
