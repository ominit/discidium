globalThis.printed = [];
globalThis.console = { log: (line) => printed.push(String(line)) };
globalThis.console.error = globalThis.console.log;
globalThis.TextEncoder = class {
  encode(text) {
    const encoded = encodeURIComponent(String(text).toWellFormed());
    const bytes = [];
    for (let at = 0; at < encoded.length; at += 1) {
      if (encoded[at] === "%") {
        bytes.push(parseInt(encoded.slice(at + 1, at + 3), 16));
        at += 2;
      } else {
        bytes.push(encoded.charCodeAt(at));
      }
    }
    return new Uint8Array(bytes);
  }
};
globalThis.TextDecoder = class {
  decode(bytes) {
    let encoded = "";
    for (const byte of bytes) {
      encoded += `%${byte.toString(16).padStart(2, "0")}`;
    }
    return decodeURIComponent(encoded);
  }
};
globalThis.atob = (text) => {
  const digits = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let held = 0;
  let bits = 0;
  let decoded = "";
  for (const digit of text.replace(/=+$/, "")) {
    const value = digits.indexOf(digit);
    if (value < 0) {
      throw new Error("not base64");
    }
    held = ((held << 6) | value) & 0xffffff;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      decoded += String.fromCharCode((held >> bits) & 0xff);
    }
  }
  return decoded;
};
{
  const graphemeLength = globalThis.graphemeLength;
  delete globalThis.graphemeLength;
  globalThis.Intl = {
    Segmenter: class {
      segment(text) {
        return {
          containing: (at) => ({ segment: text.slice(at, at + nextGrapheme(text, at)) }),
          *[Symbol.iterator]() {
            for (let at = 0; at < text.length; ) {
              const end = at + nextGrapheme(text, at);
              yield { segment: text.slice(at, end) };
              at = end;
            }
          },
        };
      }
    },
  };
  function nextGrapheme(text, at) {
    const first = text.charCodeAt(at);
    if (first < 0x80 && first !== 0x0d && !(text.charCodeAt(at + 1) >= 0x80)) {
      return 1;
    }
    for (let size = 64; ; size *= 2) {
      const length = graphemeLength(text.slice(at, at + size));
      if (length < size || at + size >= text.length) {
        return length;
      }
    }
  }
}
