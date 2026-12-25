pub type Node(msg)

@external(javascript, "../discidium_ffi.mjs", "text")
pub fn text(words: String) -> Node(msg)

@external(javascript, "../discidium_ffi.mjs", "quiet")
pub fn quiet(words: String) -> Node(msg)

@external(javascript, "../discidium_ffi.mjs", "strong")
pub fn strong(words: String) -> Node(msg)

@external(javascript, "../discidium_ffi.mjs", "markdown")
pub fn markdown(words: String) -> Node(msg)

@external(javascript, "../discidium_ffi.mjs", "button")
pub fn button(label: String, press: msg) -> Node(msg)

@external(javascript, "../discidium_ffi.mjs", "icon_button")
pub fn icon_button(label: String, icon: String, press: msg) -> Node(msg)

@external(javascript, "../discidium_ffi.mjs", "row")
pub fn row(children: List(Node(msg))) -> Node(msg)

@external(javascript, "../discidium_ffi.mjs", "column")
pub fn column(children: List(Node(msg))) -> Node(msg)
