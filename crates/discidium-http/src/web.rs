use discidium_net::Transport;

use crate::Error;

pub const WEB_APP: &str = "https://discord.com/login";

pub async fn web_build_number(transport: &Transport, page: &str) -> Result<u64, Error> {
    let html = transport
        .page(page)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse(&html).ok_or(Error::NoBuildNumber)
}

fn parse(html: &str) -> Option<u64> {
    let (_, rest) = html.split_once(r#""BUILD_NUMBER":""#)?;
    rest.split_once('"')?.0.parse().ok()
}

#[cfg(test)]
mod tests;
