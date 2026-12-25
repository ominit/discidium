import discidium.{type Message, InsertText, MessageTools}
import discidium/settings.{type Settings}
import discidium/ui
import gleam/list
import gleam/string

pub fn main() {
  discidium.plugin()
  |> discidium.add_to_message(MessageTools, button)
}

fn button(options: Settings, message: Message) {
  case message.text {
    "" -> []
    _ -> [
      ui.icon_button(
        "Quote",
        "message-circle",
        InsertText(quote(options, message)),
      ),
    ]
  }
}

fn quote(options: Settings, message: Message) -> String {
  let lines = string.split(message.text, "\n")
  let lines = case settings.is_on(options, "credit") {
    True -> list.append(lines, ["-# " <> message.author.name])
    False -> lines
  }
  lines
  |> list.map(fn(line) { "> " <> line <> "\n" })
  |> string.concat
}
