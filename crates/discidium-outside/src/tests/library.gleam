import discidium.{Do, ShowNotice}
import gleam/bit_array
import gleam/dict
import gleam/dynamic/decode
import gleam/float
import gleam/int
import gleam/json
import gleam/list
import gleam/option.{None, Some}
import gleam/order
import gleam/result
import gleam/set
import gleam/string
import gleam/string_tree
import gleam/uri

pub fn main() {
  discidium.remembering(start: fn(_) { #(Nil, [Do(ShowNotice(report()))]) }, update: fn(
    _,
    _: Nil,
  ) {
    #(Nil, [])
  })
}

fn report() -> String {
  let wrong =
    [
      #("graphemes", string.length("héé👨‍👩‍👧") == 4),
      #("flag", string.pop_grapheme("🇳🇱a") == Ok(#("🇳🇱", "a"))),
      #("lines", string.to_graphemes("a\r\nb") == ["a", "\r\n", "b"]),
      #("reverse", string.reverse("abc") == "cba"),
      #("slice", string.slice("hello there", 6, 5) == "there"),
      #("trim", string.trim("  a b \n") == "a b"),
      #("replace", string.replace("a-b-c", "-", "+") == "a+b+c"),
      #("inspect", string.inspect(#(1, Some("x"), [2.5])) == "#(1, Some(\"x\"), [2.5])"),
      #("byte size", string.byte_size("é👍") == 6),
      #("tree", string_tree.from_strings(["a", "b"]) |> string_tree.to_string == "ab"),
      #("int", int.parse("-42") == Ok(-42)),
      #("base", int.to_base16(255) == "FF"),
      #("float", float.parse("1.25") |> result.map(float.round) == Ok(1)),
      #("power", float.square_root(9.0) == Ok(3.0)),
      #("divide", 7 / 0 == 0 && -7 / 2 == -3 && int.modulo(-7, 2) == Ok(1)),
      #("sort", list.sort([3, 1, 2], int.compare) == [1, 2, 3]),
      #("sort words", list.sort(["b", "a"], string.compare) == ["a", "b"]),
      #("order", order.reverse(int.compare)(1, 2) == order.Gt),
      #("group", dict.size(list.group([1, 2, 3, 4], int.is_even)) == 2),
      #("set", set.size(set.from_list([1, 1, 2])) == 2),
      #("dict", dictionary()),
      #("bits", bit_array.to_string(<<"hé":utf8>>) == Ok("hé")),
      #("bad bits", bit_array.to_string(<<255, 254>>) == Error(Nil)),
      #("base64", bit_array.base64_encode(<<"hello":utf8>>, True) == "aGVsbG8="),
      #("unbase64", bit_array.base64_decode("aGVsbG8=") == Ok(<<"hello":utf8>>)),
      #("percent", uri.percent_encode("a b&é") == "a%20b%26%C3%A9"),
      #("query", uri.parse_query("a=1&b=2") == Ok([#("a", "1"), #("b", "2")])),
      #("uri", uri.parse("https://a.example/x?y=1") |> result.map(fn(uri) { uri.host })
        == Ok(Some("a.example"))),
      #("json", decoded()),
      #("bad json", json.parse("{", decode.int) |> result.is_error),
      #("random", int.random(10) < 10),
      #("none", option.unwrap(None, 1) == 1),
    ]
    |> list.filter(fn(check) { !check.1 })
    |> list.map(fn(check) { check.0 })
  json.object([#("wrong", json.array(wrong, json.string))]) |> json.to_string
}

fn dictionary() -> Bool {
  let many =
    list.repeat(Nil, 500)
    |> list.index_map(fn(_, index) { #(int.to_string(index), index) })
    |> dict.from_list
  let fewer = dict.filter(many, fn(_, value) { value % 2 == 0 }) |> dict.delete("0")
  let same = dict.insert(fewer, "0", 0) |> dict.delete("0")
  dict.size(many) == 500
  && dict.size(fewer) == 249
  && dict.get(fewer, "498") == Ok(498)
  && dict.get(fewer, "499") == Error(Nil)
  && fewer == same
  && dict.fold(many, 0, fn(sum, _, value) { sum + value }) == 124_750
  && dict.merge(fewer, many) == many
}

type Person {
  Person(name: String, ages: List(Int))
}

fn decoded() -> Bool {
  let person = {
    use name <- decode.field("name", decode.string)
    use ages <- decode.field("ages", decode.list(decode.int))
    decode.success(Person(name:, ages:))
  }
  json.parse("{\"name\": \"Ada\", \"ages\": [1, 2]}", person) == Ok(Person("Ada", [1, 2]))
}
