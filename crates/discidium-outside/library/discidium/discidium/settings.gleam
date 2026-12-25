pub type Settings

@external(javascript, "../discidium_ffi.mjs", "is_on")
pub fn is_on(settings: Settings, key: String) -> Bool

@external(javascript, "../discidium_ffi.mjs", "setting_text")
pub fn text(settings: Settings, key: String) -> String
