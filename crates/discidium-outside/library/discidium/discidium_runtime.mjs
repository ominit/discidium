import { Ok, Error as Failed, toList } from "./gleam.mjs";
import {
  After,
  Ask,
  Author,
  CopyText,
  Draft,
  Fetch,
  InsertText,
  Message,
  MessageBelow,
  MessageTools,
  Send,
} from "./discidium.mjs";
import { Failure, Response } from "./discidium/internet.mjs";
import { Some } from "../gleam_stdlib/gleam/option.mjs";
import { main } from "../plugin/main.mjs";

let plugin;
let state;
let settings;
let out;
let lastWait = 0;
const presses = new Map();
const waiting = new Map();
const spots = new Map();

function settle([next, effects]) {
  if (next !== state) {
    state = next;
    out.changed = spots.size > 0;
  }
  for (const effect of effects) {
    perform(effect);
  }
}

function dispatch(msg) {
  settle(plugin.update(state, msg));
}

function wait(action) {
  lastWait += 1;
  waiting.set(lastWait, action);
  return lastWait;
}

function perform(effect) {
  if (effect instanceof Fetch) {
    fetch(effect[0], (result) => dispatch(effect[1](result)));
  } else if (effect instanceof After) {
    out.sleeps.push([wait(() => dispatch(effect.send)), effect.milliseconds]);
  } else {
    const action = effect[0];
    if (action instanceof InsertText) {
      out.actions.push({ insert: action[0] });
    } else if (action instanceof CopyText) {
      out.actions.push({ copy: action[0] });
    } else {
      out.actions.push({ notice: action[0] });
    }
  }
}

function fetch(request, action) {
  out.fetches.push({
    id: wait(action),
    method: request.method.constructor.name.toUpperCase(),
    url: request.url,
    headers: request.headers.toArray(),
    body: request.body,
  });
}

function decide(id, sending) {
  if (sending instanceof Ask) {
    fetch(sending[0], (result) => answering(id, () => sending[1](result)));
  } else if (sending instanceof Send) {
    out.answers.push([id, { text: sending[0] }]);
  } else {
    out.answers.push([id, { stop: sending.why }]);
  }
}

function answering(id, action) {
  try {
    decide(id, action());
  } catch (error) {
    out.answers.push([id, { failed: describe(error) }]);
    throw error;
  }
}

function placeOf(spot) {
  if (spot.place === undefined) {
    return "composer-tools";
  }
  if (spot.place instanceof MessageTools) {
    return "message-tools";
  }
  return spot.place instanceof MessageBelow ? "message-below" : "message-text";
}

function begin() {
  waiting.clear();
  settle(plugin.start(settings));
}

function read(message) {
  const { id, name, bot } = message.author;
  const author = new Author(id, name, bot);
  return new Message(message.id, message.channel, message.text, author, message.own);
}

function draw({ key, slot, message }) {
  const spot = spots.get(slot);
  const nodes = message ? spot.view(state, read(message)) : spot.view(state);
  const buttons = [];
  const drawn = JSON.stringify(nodes.toArray(), function (name, value) {
    return name === "press" && this.type === "button"
      ? `${key}#${buttons.push(value) - 1}`
      : value;
  });
  if (buttons.length > 0) {
    presses.set(key, buttons);
  } else {
    presses.delete(key);
  }
  return drawn;
}

const jobs = {
  start(values) {
    settings = values;
    plugin = main();
    for (const spot of plugin.spots) {
      if (!spots.has(placeOf(spot))) {
        spots.set(placeOf(spot), spot);
      }
    }
    begin();
    out.uses = {
      messages: plugin.message instanceof Some,
      sending: plugin.send instanceof Some,
      slots: Object.fromEntries([...spots].map(([slot, spot]) => [slot, spot.replace])),
    };
  },
  configure(values) {
    settings = values;
    out.changed = spots.size > 0;
    if (plugin.settings instanceof Some) {
      dispatch(plugin.settings[0](settings));
    } else {
      begin();
    }
  },
  message(message) {
    if (plugin.message instanceof Some) {
      for (const msg of plugin.message[0](state, read(message))) {
        dispatch(msg);
      }
    }
  },
  press(id) {
    const at = id.lastIndexOf("#");
    const buttons = presses.get(id.slice(0, at));
    const button = Number(id.slice(at + 1));
    if (buttons && button in buttons) {
      dispatch(buttons[button]);
    }
  },
  send([id, { text, channel, edit }]) {
    answering(id, () => plugin.send[0](state, new Draft(text, channel, edit)));
  },
  draw({ forget, wanted }) {
    if (forget) {
      presses.clear();
    }
    out.drawn = wanted.map((one) => {
      try {
        return draw(one);
      } catch (error) {
        fail(error);
        return "[]";
      }
    });
  },
  fetched([id, { response, failure }]) {
    let result;
    if (response) {
      const headers = toList(response.headers);
      result = new Ok(new Response(response.status, headers, response.body));
    } else {
      result = new Failed(new Failure(failure));
    }
    go(id, result);
  },
  timer: go,
};

function go(id, result) {
  const action = waiting.get(id);
  if (action) {
    waiting.delete(id);
    action(result);
  }
}

function describe(error) {
  if (error?.gleam_error) {
    return `${error.message} (${error.file.replaceAll("\\", "/")}:${error.line})`;
  }
  if (error instanceof RangeError) {
    return "A function called itself too many times";
  }
  return String(error?.message ?? error);
}

function fail(error) {
  if (error === null || error?.message === "out of memory") {
    throw error;
  }
  out.problem ??= describe(error);
}

export function give(job) {
  out = { actions: [], answers: [], fetches: [], sleeps: [], logs: globalThis.printed.splice(0) };
  const [[name, payload]] = Object.entries(JSON.parse(job));
  try {
    jobs[name](payload);
  } catch (error) {
    fail(error);
  }
  out.logs.push(...globalThis.printed.splice(0));
  const { sleeps, ...rest } = out;
  return JSON.stringify([sleeps, rest]);
}
