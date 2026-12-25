import discidium.{type Message, Fetch, MessageBelow, MessageTools}
import discidium/id.{type Id}
import discidium/internet.{type Failure, type Response}
import discidium/ui
import gleam/dict.{type Dict}
import gleam/dynamic/decode
import gleam/json
import gleam/result
import gleam/string
import gleam/uri

const wikipedia = "https://en.wikipedia.org/api/rest_v1/page/summary/"

const longest = 60

pub type Msg {
  Asked(Message)
  Answered(Id(Message), Result(Response, Failure))
}

pub fn main() {
  discidium.remembering(start: fn(_) { #(dict.new(), []) }, update:)
  |> discidium.add_to_message(MessageTools, button)
  |> discidium.add_to_message(MessageBelow, answer)
}

fn update(found: Dict(Id(Message), String), msg: Msg) {
  case msg {
    Asked(message) -> {
      let page = string.trim(message.text) |> string.replace(" ", "_")
      let request = internet.get(wikipedia <> uri.percent_encode(page))
      #(dict.insert(found, message.id, "Looking it up"), [
        Fetch(request, Answered(message.id, _)),
      ])
    }
    Answered(message, answer) -> #(
      dict.insert(found, message, summary(answer)),
      [],
    )
  }
}

fn summary(answer: Result(Response, Failure)) -> String {
  case answer {
    Ok(response) if response.status == 200 ->
      json.parse(response.body, decode.at(["extract"], decode.string))
      |> result.unwrap("Wikipedia's answer made no sense.")
    Ok(_) -> "Wikipedia has no page called that."
    Error(failure) -> "Couldn't look it up: " <> failure.reason
  }
}

fn button(_, message: Message) {
  case string.length(message.text) {
    0 -> []
    length if length > longest -> []
    _ -> [ui.icon_button("Look up", "search", Asked(message))]
  }
}

fn answer(found: Dict(Id(Message), String), message: Message) {
  case dict.get(found, message.id) {
    Ok(text) -> [ui.quiet(text)]
    Error(_) -> []
  }
}
