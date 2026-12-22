#[derive(Clone, Copy, Debug)]
pub enum Traffic<'a> {
    GatewayConnected {
        url: &'a str,
    },
    GatewayReceived(&'a str),
    GatewaySent(&'a str),
    Http {
        method: &'a str,
        path: &'a str,
        request_body: Option<&'a str>,
        status: u16,
        response_body: &'a str,
    },
}

pub trait Tap: Send + Sync {
    fn record(&self, traffic: Traffic<'_>);
}
