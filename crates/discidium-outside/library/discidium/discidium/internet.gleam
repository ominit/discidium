pub type Method {
  Get
  Post
  Put
  Patch
  Delete
}

pub type Request {
  Request(
    method: Method,
    url: String,
    headers: List(#(String, String)),
    body: String,
  )
}

pub type Response {
  Response(status: Int, headers: List(#(String, String)), body: String)
}

pub type Failure {
  Failure(reason: String)
}

pub fn get(url: String) -> Request {
  Request(method: Get, url:, headers: [], body: "")
}

pub fn post(url: String, body: String) -> Request {
  Request(method: Post, url:, headers: [], body:)
}

pub fn header(request: Request, name: String, value: String) -> Request {
  Request(..request, headers: [#(name, value), ..request.headers])
}
