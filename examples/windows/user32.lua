-- Another library beside the open one. Open C:\Windows\System32\kernel32.dll
-- in dlli and run this from its .lua tab in the Call window: user32.dll is
-- found in System32 and declared from Windows metadata (dlli writes
-- decls\user32.dll.h the first time).

local k = dlli.load()
local user32 = dlli.load_from("user32.dll")

print("screen", user32.GetSystemMetrics(user32.SM_CXSCREEN),
    user32.GetSystemMetrics(user32.SM_CYSCREEN))

local title, n = dlli.buffer(256, true)
user32.GetWindowTextW(user32.GetForegroundWindow(), title, n)
print("in front", dlli.string(title))

return k.GetTickCount()
