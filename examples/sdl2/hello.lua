-- Hello, SDL: a window with a square bouncing in it, for about two
-- seconds or until it's closed. Open SDL2.dll in dlli, put SDL2.dll.h in
-- decls\, and run this from the Call window's Script tab.

local sdl = dlli.load()

local function check(ok, what)
    if not ok then
        error(what .. ": " .. ffi.string(sdl.SDL_GetError()), 2)
    end
end

check(sdl.SDL_Init(sdl.SDL_INIT_VIDEO) == 0, "SDL_Init")

local window = sdl.SDL_CreateWindow("Hello from dlli", sdl.SDL_WINDOWPOS_CENTERED,
    sdl.SDL_WINDOWPOS_CENTERED, 480, 320, sdl.SDL_WINDOW_SHOWN)
check(window ~= nil, "SDL_CreateWindow")
local renderer = sdl.SDL_CreateRenderer(window, -1, 0)
check(renderer ~= nil, "SDL_CreateRenderer")

local event = ffi.new("SDL_Event")
local box = ffi.new("SDL_Rect", { 20, 20, 60, 60 })
local dx, dy = 4, 3
local frames = 0
local start = sdl.SDL_GetTicks()

while sdl.SDL_GetTicks() - start < 2000 do
    local quit = false
    while sdl.SDL_PollEvent(event) ~= 0 do
        if event.type == sdl.SDL_QUIT then
            quit = true
        end
    end
    if quit then
        break
    end

    if box.x + dx < 0 or box.x + box.w + dx > 480 then dx = -dx end
    if box.y + dy < 0 or box.y + box.h + dy > 320 then dy = -dy end
    box.x, box.y = box.x + dx, box.y + dy

    sdl.SDL_SetRenderDrawColor(renderer, 24, 24, 32, 255)
    sdl.SDL_RenderClear(renderer)
    sdl.SDL_SetRenderDrawColor(renderer, 255, 180, 0, 255)
    sdl.SDL_RenderFillRect(renderer, box)
    sdl.SDL_RenderPresent(renderer)
    frames = frames + 1
    dlli.sleep(16)
end

local w, h = ffi.new("int[1]"), ffi.new("int[1]")
sdl.SDL_GetWindowSize(window, w, h)
print(("drew %d frames in a %dx%d window"):format(frames, w[0], h[0]))

sdl.SDL_DestroyRenderer(renderer)
sdl.SDL_DestroyWindow(window)
sdl.SDL_Quit()
return frames, w[0], h[0]
