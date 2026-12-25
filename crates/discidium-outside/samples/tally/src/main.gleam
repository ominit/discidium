import discidium.{type Author, type Message, MessageBelow}
import discidium/id.{type Id}
import discidium/settings.{type Settings}
import discidium/ui
import gleam/dict.{type Dict}
import gleam/int
import gleam/option
import gleam/result

pub type State {
  State(from: Int, counts: Dict(Id(Author), Int))
}

pub type Msg {
  Heard(Id(Author))
  Changed(from: Int)
}

pub fn main() {
  discidium.remembering(start:, update:)
  |> discidium.on_settings(fn(options) { Changed(from(options)) })
  |> discidium.on_message(fn(_, message) { [Heard(message.author.id)] })
  |> discidium.add_to_message(MessageBelow, count)
}

fn start(options: Settings) {
  #(State(from: from(options), counts: dict.new()), [])
}

fn from(options: Settings) -> Int {
  settings.text(options, "from") |> int.parse |> result.unwrap(1)
}

fn update(state: State, msg: Msg) {
  case msg {
    Heard(author) -> {
      let more = fn(count) { option.unwrap(count, 0) + 1 }
      let counts = dict.upsert(state.counts, author, more)
      #(State(..state, counts:), [])
    }
    Changed(from:) -> #(State(..state, from:), [])
  }
}

fn count(state: State, message: Message) {
  case dict.get(state.counts, message.author.id) {
    Ok(count) if count >= state.from -> [
      ui.quiet(messages(count) <> " since you opened Discidium"),
    ]
    _ -> []
  }
}

fn messages(count: Int) -> String {
  case count {
    1 -> "1 message"
    _ -> int.to_string(count) <> " messages"
  }
}
