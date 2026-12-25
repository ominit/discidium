export function identity(value) {
  return value;
}

function setting(settings, key, kind) {
  const value = settings[key];
  if (typeof value !== kind) {
    const wanted = kind === "boolean" ? "a toggle" : "a choice or text setting";
    throw new Error(`plugin.json has no setting "${key}" that is ${wanted}`);
  }
  return value;
}

export function is_on(settings, key) {
  return setting(settings, key, "boolean");
}

export function setting_text(settings, key) {
  return setting(settings, key, "string");
}

export function text(text) {
  return { type: "text", text };
}

export function quiet(text) {
  return { type: "text", text, tone: "quiet" };
}

export function strong(text) {
  return { type: "text", text, tone: "strong" };
}

export function markdown(text) {
  return { type: "markdown", text };
}

export function button(label, press) {
  return { type: "button", label, press };
}

export function icon_button(label, icon, press) {
  return { type: "button", label, icon, press };
}

export function row(children) {
  return { type: "row", children: children.toArray() };
}

export function column(children) {
  return { type: "column", children: children.toArray() };
}
