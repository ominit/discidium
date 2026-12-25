import discidium/id.{type Id}
import discidium/internet.{type Failure, type Request, type Response}
import discidium/settings.{type Settings}
import discidium/ui.{type Node}
import gleam/option.{type Option, None, Some}

pub type Channel

pub type Author {
  Author(id: Id(Author), name: String, bot: Bool)
}

pub type Message {
  Message(
    id: Id(Message),
    channel: Id(Channel),
    text: String,
    author: Author,
    own: Bool,
  )
}

pub type Draft {
  Draft(text: String, channel: Id(Channel), edit: Bool)
}

pub type Action {
  InsertText(String)
  CopyText(String)
  ShowNotice(String)
}

pub type Effect(msg) {
  Do(Action)
  Fetch(Request, fn(Result(Response, Failure)) -> msg)
  After(milliseconds: Int, send: msg)
}

pub type Sending {
  Send(String)
  Stop(why: String)
  Ask(Request, fn(Result(Response, Failure)) -> Sending)
}

pub type Place {
  MessageText
  MessageBelow
  MessageTools
}

type Spot(state, msg) {
  OnMessage(
    place: Place,
    replace: Bool,
    view: fn(state, Message) -> List(Node(msg)),
  )
  InComposer(replace: Bool, view: fn(state) -> List(Node(msg)))
}

pub opaque type Plugin(state, msg) {
  Plugin(
    start: fn(Settings) -> #(state, List(Effect(msg))),
    update: fn(state, msg) -> #(state, List(Effect(msg))),
    settings: Option(fn(Settings) -> msg),
    message: Option(fn(state, Message) -> List(msg)),
    send: Option(fn(state, Draft) -> Sending),
    spots: List(Spot(state, msg)),
  )
}

pub fn plugin() -> Plugin(Settings, Action) {
  remembering(
    start: fn(settings) { #(settings, []) },
    update: fn(state, action) { #(state, [Do(action)]) },
  )
}

pub fn remembering(
  start start: fn(Settings) -> #(state, List(Effect(msg))),
  update update: fn(state, msg) -> #(state, List(Effect(msg))),
) -> Plugin(state, msg) {
  Plugin(start:, update:, settings: None, message: None, send: None, spots: [])
}

pub fn on_settings(
  plugin: Plugin(state, msg),
  handler: fn(Settings) -> msg,
) -> Plugin(state, msg) {
  Plugin(..plugin, settings: Some(handler))
}

pub fn on_message(
  plugin: Plugin(state, msg),
  handler: fn(state, Message) -> List(msg),
) -> Plugin(state, msg) {
  Plugin(..plugin, message: Some(handler))
}

pub fn on_send(
  plugin: Plugin(state, msg),
  handler: fn(state, Draft) -> Sending,
) -> Plugin(state, msg) {
  Plugin(..plugin, send: Some(handler))
}

pub fn add_to_message(
  plugin: Plugin(state, msg),
  place: Place,
  view: fn(state, Message) -> List(Node(msg)),
) -> Plugin(state, msg) {
  with_spot(plugin, OnMessage(place:, replace: False, view:))
}

pub fn replace_in_message(
  plugin: Plugin(state, msg),
  place: Place,
  view: fn(state, Message) -> List(Node(msg)),
) -> Plugin(state, msg) {
  with_spot(plugin, OnMessage(place:, replace: True, view:))
}

pub fn add_to_composer(
  plugin: Plugin(state, msg),
  view: fn(state) -> List(Node(msg)),
) -> Plugin(state, msg) {
  with_spot(plugin, InComposer(replace: False, view:))
}

pub fn replace_composer_tools(
  plugin: Plugin(state, msg),
  view: fn(state) -> List(Node(msg)),
) -> Plugin(state, msg) {
  with_spot(plugin, InComposer(replace: True, view:))
}

fn with_spot(
  plugin: Plugin(state, msg),
  spot: Spot(state, msg),
) -> Plugin(state, msg) {
  Plugin(..plugin, spots: [spot, ..plugin.spots])
}
