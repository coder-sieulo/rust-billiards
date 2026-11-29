import { DiscordSDK } from "@discord/embedded-app-sdk";

const identity = document.querySelector("#identity");

async function connect() {
  const params = new URLSearchParams(location.search);
  if (window.parent === window || !params.has("frame_id")) {
    identity.textContent = "Chế độ tập";
    return;
  }

  const config = await fetch("./api/config").then((response) => {
    if (!response.ok) throw new Error("Discord configuration unavailable");
    return response.json();
  });
  const sdk = new DiscordSDK(config.client_id);
  await sdk.ready();
  const { code } = await sdk.commands.authorize({
    client_id: config.client_id,
    response_type: "code",
    prompt: "none",
    scope: ["identify"],
  });
  const response = await fetch("./api/token", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ code }),
  });
  if (!response.ok) throw new Error("Discord authorization failed");

  const { access_token } = await response.json();
  const { user } = await sdk.commands.authenticate({ access_token });
  if (!user) throw new Error("Discord user unavailable");
  const avatar = avatarFor(user);
  const name = user.global_name || user.username;
  globalThis.poolPlayer = { id: user.id, name, avatar, instanceId: sdk.instanceId };
  identity.textContent = name;
  if (avatar) {
    const image = new Image();
    image.alt = "";
    image.src = avatar;
    identity.prepend(image);
  }
  if (config.multiplayer) connectRoom(sdk, access_token);
  else showPractice();
}

function avatarFor(user) {
  if (user.avatar) return `/discord-cdn/avatars/${user.id}/${user.avatar}.png?size=64`;
  const index = user.discriminator && user.discriminator !== "0"
    ? Number(user.discriminator) % 5
    : Number((BigInt(user.id) >> 22n) % 6n);
  return `/discord-cdn/embed/avatars/${index}.png`;
}

function connectRoom(sdk, token) {
  const connection = document.querySelector("#connection");
  let participants = new Map();
  let socket;
  let seat = null;
  let pending;
  let lastState;
  let lastRoster;
  let attempts = 0;
  let closed = false;
  let roomCode;
  let creating = false;
  let connecting = false;
  let reconnecting = false;
  const entry = document.querySelector("#room-entry");
  const waiting = document.querySelector("#room-wait");
  const readyButton = document.querySelector("#room-ready");
  const notice = document.querySelector("#lobby-notice");
  document.querySelector("#lobby-practice").hidden = true;
  document.querySelector("#lobby-online").hidden = false;
  notice.textContent = "";
  globalThis.poolOnline = true;
  globalThis.poolTakeState = () => {
    const value = pending;
    pending = undefined;
    return value;
  };
  globalThis.poolSend = (json) => {
    if (socket?.readyState === WebSocket.OPEN && seat !== null) socket.send(json);
  };

  const notify = (message) => {
    connection.textContent = message;
    connection.hidden = !message;
    notice.textContent = message;
  };
  const renderRoster = () => {
    if (!lastState) return;
    const roster = lastState.players.map((player, index) => {
      const user = player && participants.get(player.id);
      return {
        name: user?.global_name || user?.username || player?.name || "Ghế trống",
        avatar: user ? avatarFor(user) : player?.avatar_url,
        active: lastState.phase !== "waiting" && lastState.phase !== "game_over" && index === lastState.active,
        group: lastState.groups[index],
        wins: lastState.wins?.[index] ?? 0,
      };
    });
    const order = lastState.pocketed_order ?? [];
    const key = JSON.stringify([roster, order]);
    if (key === lastRoster) return;
    lastRoster = key;
    renderScoreboard(roster, order, "online");
  };
  const updateParticipants = ({ participants: users }) => {
    participants = new Map(users.map((user) => [user.id, user]));
    renderRoster();
  };
  sdk.commands.getInstanceConnectedParticipants().then(updateParticipants).catch(() => {});
  sdk.subscribe("ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE", updateParticipants).catch(() => {});

  const open = () => {
    if (closed) return;
    const wsUrl = new URL("./ws", location.href);
    wsUrl.protocol = location.protocol === "https:" ? "wss:" : "ws:";
    socket = new WebSocket(wsUrl);
    socket.addEventListener("open", () => {
      socket.send(JSON.stringify({ token, instance_id: sdk.instanceId, room_code: roomCode, create: creating }));
    });
    socket.addEventListener("message", ({ data }) => {
      let message;
      try { message = JSON.parse(data); } catch { return; }
      if (message.type === "joined") {
        seat = message.seat;
        creating = false;
        connecting = false;
        reconnecting = false;
        entry.hidden = true;
        waiting.hidden = false;
        document.querySelector("#room-display").value = roomCode;
        attempts = 0;
        notify(seat === null ? "Đang xem ván" : "");
      } else if (message.type === "snapshot") {
        const before = lastState?.phase;
        lastState = message.state;
        if (lastState.phase === "waiting") {
          for (const [index, row] of [...document.querySelectorAll("#room-roster li")].entries()) {
            const name = lastState.players[index]?.name ?? "Ghế trống";
            row.textContent = lastState.players[index]
              ? `${name} · ${lastState.ready[index] ? "Sẵn sàng" : "Đang chuẩn bị"}` : name;
          }
          readyButton.hidden = seat === null;
          readyButton.textContent = lastState.ready[seat] ? "Hủy sẵn sàng" : "Sẵn sàng";
          if (!lobby.open) lobby.showModal();
        } else {
          if (lobby.open) lobby.close();
          if (before === "waiting" && lastState.phase === "aiming") {
            showVersus(...lastState.players.map((player) => player?.name ?? "Người chơi"));
          }
        }
        notify(seat === null ? "Đang xem ván" : "");
        pending = JSON.stringify([seat, lastState]);
        renderRoster();
      } else if (message.type === "rejected") {
        notify(message.reason);
        if (message.request === 0 && seat === null && (!lastState || reconnecting)) {
          connecting = false;
          roomCode = undefined;
          entry.hidden = false;
          waiting.hidden = true;
          socket.close();
        }
      }
    });
    socket.addEventListener("close", () => {
      seat = null;
      if (lastState) pending = JSON.stringify([null, lastState]);
      if (closed || !roomCode) return;
      if (attempts >= 10) {
        notify("Mất kết nối · Mở lại Activity để vào phòng");
        return;
      }
      reconnecting = true;
      notify("Mất kết nối · Đang thử vào lại…");
      setTimeout(open, Math.min(500 * 2 ** attempts++, 4000));
    });
  };
  window.addEventListener("pagehide", () => {
    closed = true;
    socket?.close();
  }, { once: true });
  function enter(code, create) {
    if (connecting || roomCode) return;
    roomCode = code;
    creating = create;
    connecting = true;
    notify("Đang kết nối phòng…");
    open();
  }
  document.querySelector("#create-room").addEventListener("click", () => {
    const alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    const code = Array.from(crypto.getRandomValues(new Uint8Array(8)), (byte) => alphabet[byte % alphabet.length]).join("");
    enter(code, true);
  });
  document.querySelector("#join-room").addEventListener("submit", (event) => {
    event.preventDefault();
    enter(document.querySelector("#room-code").value.trim().toUpperCase(), false);
  });
  document.querySelector("#copy-room").addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(roomCode);
      notice.textContent = "Đã sao chép mã phòng";
    } catch {
      notice.textContent = "Hãy chọn và sao chép mã phòng hiển thị ở trên.";
    }
  });
  readyButton.addEventListener("click", () => {
    if (seat !== null && lastState?.phase === "waiting" && socket?.readyState === WebSocket.OPEN) {
      socket.send(JSON.stringify({ type: "ready", ready: !lastState.ready[seat] }));
    }
  });
}

document.querySelector("#restart").addEventListener("click", () => {
  globalThis.poolRestart = true;
});

const mute = document.querySelector("#mute");
let muted = false;
let audio;
let lastSound = 0;
function unlockSound() {
  if (!("AudioContext" in window)) return;
  audio ??= new AudioContext();
  if (audio.state === "suspended") audio.resume().catch(() => {});
}
document.addEventListener("pointerdown", unlockSound);
document.addEventListener("keydown", unlockSound);
mute.addEventListener("click", () => {
  muted = !muted;
  mute.textContent = muted ? "Bật tiếng" : "Tắt tiếng";
  mute.setAttribute("aria-pressed", String(muted));
});
globalThis.poolSound = (kind, strength) => {
  if (muted || audio?.state !== "running" || audio.currentTime - lastSound < 0.025) return;
  const time = audio.currentTime;
  lastSound = time;
  const [frequency, end, duration, overtone] = {
    cue: [680, 240, 0.055, 2.4],
    ball: [1440, 900, 0.037, 1.81],
    pocket: [210, 70, 0.125, 2.08],
  }[kind];
  const tone = audio.createOscillator();
  const gain = audio.createGain();
  tone.type = kind === "ball" ? "triangle" : "sine";
  tone.frequency.setValueAtTime(frequency, time);
  tone.frequency.exponentialRampToValueAtTime(end, time + duration);
  gain.gain.setValueAtTime(Math.max(0.012, strength * 0.12), time);
  gain.gain.exponentialRampToValueAtTime(0.001, time + duration);
  tone.connect(gain).connect(audio.destination);
  tone.start(time);
  tone.stop(time + duration);
  const click = audio.createOscillator();
  const transient = audio.createGain();
  click.frequency.setValueAtTime(frequency * overtone, time);
  transient.gain.setValueAtTime(Math.max(0.002, strength * 0.055), time);
  transient.gain.exponentialRampToValueAtTime(0.0001, time + duration * 0.46);
  click.connect(transient).connect(audio.destination);
  click.start(time);
  click.stop(time + duration * 0.46);
};

const shotTrack = document.querySelector("#shot-track");
const pullHandle = document.querySelector("#shoot");
const powerValue = document.querySelector("#power-value");
let pull;
let pullPower = 0;
let pendingShot;
let keyboardPower = 1;

const verticalPower = matchMedia("(min-width: 760px) and (orientation: landscape)");
function pullTravel(vertical) {
  return Math.max(1, (vertical ? shotTrack.clientHeight - pullHandle.offsetHeight
    : shotTrack.clientWidth - pullHandle.offsetWidth) - 8);
}
function pullFraction(event) {
  return Math.min(1, Math.max(0, ((pull.vertical ? event.clientY : event.clientX) - pull.start) / pullTravel(pull.vertical)));
}
function showPower(value) {
  pullPower = value;
  shotTrack.style.setProperty("--pull-distance", `${value * pullTravel(verticalPower.matches)}px`);
  shotTrack.style.setProperty("--pull-progress", `${value * 100}%`);
  powerValue.value = `${Math.round(value * 100)}%`;
}
verticalPower.addEventListener("change", () => {
  pull = undefined;
  shotTrack.classList.remove("pulling");
  showPower(0);
});
function queueShot(value) {
  if (pullHandle.disabled || pendingShot !== undefined || value < 0.08) return;
  pendingShot = value;
}
globalThis.poolShotPower = () => pendingShot ?? pullPower;
globalThis.poolConsumeShot = () => {
  if (pendingShot === undefined) return false;
  pendingShot = undefined;
  showPower(0);
  return true;
};
globalThis.poolSetPullEnabled = (enabled, breaking) => {
  keyboardPower = breaking ? 1 : .55;
  if (!enabled) {
    finishAimDrag(false);
    pendingShot = undefined;
    pull = undefined;
    showPower(0);
    shotTrack.classList.remove("pulling");
  }
};
pullHandle.addEventListener("pointerdown", (event) => {
  if (event.button !== 0 || pull || aimDrag || pullHandle.disabled) return;
  const vertical = verticalPower.matches;
  pull = { id: event.pointerId, vertical, start: vertical ? event.clientY : event.clientX };
  pullHandle.setPointerCapture(event.pointerId);
  shotTrack.classList.add("pulling");
});
pullHandle.addEventListener("pointermove", (event) => {
  if (pull?.id !== event.pointerId) return;
  showPower(pullFraction(event));
});
function finishPull(event, release = false) {
  if (pull?.id !== event.pointerId) return;
  if (release) {
    queueShot(pullFraction(event));
  }
  pull = undefined;
  shotTrack.classList.remove("pulling");
  if (pendingShot === undefined) showPower(0);
}
pullHandle.addEventListener("pointerup", (event) => finishPull(event, true));
pullHandle.addEventListener("pointercancel", finishPull);
pullHandle.addEventListener("lostpointercapture", finishPull);
pullHandle.addEventListener("click", (event) => {
  if (event.detail === 0) queueShot(keyboardPower);
});
document.addEventListener("keydown", (event) => {
  if (event.code === "Escape") finishAimDrag(false);
  if (event.code === "Escape" && pull) {
    pull = undefined;
    shotTrack.classList.remove("pulling");
    showPower(0);
  }
  if (event.code !== "Space" || event.repeat || document.querySelector("dialog[open]") || pullHandle.disabled
      || (event.target instanceof Element && event.target.closest("button, summary, a, input"))) return;
  event.preventDefault();
  queueShot(keyboardPower);
});

const groupRows = [0, 1].map((index) => document.querySelector(`#balls-${index}`));
const eightSlot = document.querySelector("#eight-slot");
let visibleGroups = ["solids", "stripes"];
const seats = [...document.querySelectorAll("#players [data-seat]")];
const ballColors = [
  "", "#e4a822", "#335dbc", "#c33839", "#7d44a3",
  "#d47630", "#2d865c", "#8b303a", "#202524",
];
let displayedOrder = [];
let desiredOrder = [];
let pocketDeadlines = [];
let trayTimer;
let scoreboardMode;

function numberedBall(number, tag = "li") {
  const item = document.createElement(tag);
  const stripes = number > 8;
  const potted = displayedOrder.includes(number);
  item.className = `potted-ball${stripes ? " striped" : ""}${potted ? " is-pocketed" : ""}`;
  item.style.setProperty("--ball", ballColors[stripes ? number - 8 : number]);
  item.setAttribute("aria-label", `Bi số ${number}${potted ? ", đã vào lỗ" : ""}`);
  const badge = document.createElement("span");
  badge.setAttribute("aria-hidden", "true");
  badge.textContent = number;
  item.append(badge);
  return item;
}

function drawPocketTray() {
  groupRows.forEach((row, index) => {
    const striped = visibleGroups[index] === "stripes";
    row.setAttribute("aria-label", striped ? "Bi sọc" : "Bi trơn");
    row.replaceChildren(...Array.from({length: 7}, (_, offset) => numberedBall((striped ? 9 : 1) + offset)));
  });
  eightSlot.replaceChildren(numberedBall(8, "div"));
}

function showNextPocketedBall() {
  if (trayTimer !== undefined || displayedOrder.length >= desiredOrder.length) return;
  const wait = Math.max(0, pocketDeadlines[displayedOrder.length] - performance.now());
  trayTimer = setTimeout(() => {
    trayTimer = undefined;
    const now = performance.now();
    while (displayedOrder.length < desiredOrder.length && pocketDeadlines[displayedOrder.length] <= now) {
      displayedOrder.push(desiredOrder[displayedOrder.length]);
    }
    drawPocketTray();
    showNextPocketedBall();
  }, wait);
}

function renderScoreboard(roster, order, mode) {
  visibleGroups = roster.map(({group}, index) => group || (index === 0 ? "solids" : "stripes"));
  const balls = order.filter((number) => Number.isInteger(number) && number >= 1 && number <= 15);
  if (scoreboardMode !== mode || !desiredOrder.every((number, index) => number === balls[index])) {
    if (trayTimer !== undefined) clearTimeout(trayTimer);
    trayTimer = undefined;
    displayedOrder = balls.slice();
    pocketDeadlines = balls.map(() => 0);
    drawPocketTray();
  } else {
    const readyAt = performance.now() + 365;
    pocketDeadlines.push(...balls.slice(desiredOrder.length).map(() => readyAt));
  }
  scoreboardMode = mode;
  desiredOrder = balls;
  showNextPocketedBall();
  drawPocketTray();
  roster.forEach(({ name, avatar, active, group, wins }, index) => {
    const seat = seats[index];
    seat.setAttribute("aria-current", String(active));
    seat.querySelector("strong").textContent = name;
    const picture = seat.querySelector(".seat-picture");
    if (avatar !== (picture.dataset.avatar || undefined)) {
      picture.replaceChildren();
      if (avatar) {
        const image = new Image();
        image.alt = "";
        image.src = avatar;
        picture.append(image);
      }
      picture.dataset.avatar = avatar ?? "";
    }
    picture.hidden = !avatar;
    const count = balls.filter((number) => group === "solids" ? number < 8 : number > 8).length;
    const groupName = group === "solids" ? "Trơn" : "Sọc";
    seat.querySelector("small").textContent = group ? `${groupName} · ${count}/7` : "Bàn mở";
    document.querySelector(`#win-${index}`).value = wins;
  });
}

globalThis.poolSetLocalScore = (first, second, active, groupA, groupB, order) => {
  const groups = [groupA, groupB];
  const wins = [first, second];
  renderScoreboard(groups.map((group, index) => ({
    name: `Người chơi ${index + 1}`, active: index === active, group, wins: wins[index],
  })), order ? order.split(",").map(Number) : [], "offline");
};

const canvas = document.querySelector("#pool");
const mouseInput = matchMedia("(pointer: fine)");
let aimAdjustment = 0;
let aimDrag;

function moveAimDrag(dx, dy, fine) {
  if (!aimDrag || pullHandle.disabled) return;
  if (aimDrag.mouse) {
    aimDrag.draw = Math.max(0, aimDrag.draw + dy);
    const fullDraw = Math.min(190, Math.max(110, canvas.clientHeight * 0.32));
    showPower(Math.min(1, Math.max(0, (aimDrag.draw - 10) / fullDraw)));
  }
  if (pullPower === 0) aimAdjustment -= dx * (fine ? 0.0015 : 0.005);
}

function finishAimDrag(release) {
  if (!aimDrag) return;
  const { id, mouse } = aimDrag;
  aimDrag = undefined;
  if (release && mouse) queueShot(pullPower);
  showPower(0);
  shotTrack.classList.remove("pulling");
  if (document.pointerLockElement === canvas) document.exitPointerLock();
  if (canvas.hasPointerCapture(id)) canvas.releasePointerCapture(id);
}

canvas.addEventListener("pointerdown", (event) => {
  if (event.button !== 0 || aimDrag || pull || pullHandle.disabled) return;
  const mouse = event.pointerType === "mouse";
  aimDrag = { id: event.pointerId, x: event.clientX, y: event.clientY, draw: 0, mouse };
  canvas.setPointerCapture(event.pointerId);
  if (mouse) {
    shotTrack.classList.add("pulling");
    try {
      canvas.requestPointerLock?.()?.catch(() => {});
    } catch {
      // Pointer capture provides the drag when an embedded client rejects pointer lock.
    }
  }
});
canvas.addEventListener("pointermove", (event) => {
  if (aimDrag?.id !== event.pointerId || document.pointerLockElement === canvas) return;
  moveAimDrag(event.clientX - aimDrag.x, event.clientY - aimDrag.y, event.shiftKey);
  aimDrag.x = event.clientX;
  aimDrag.y = event.clientY;
});
document.addEventListener("mousemove", (event) => {
  if (document.pointerLockElement === canvas) moveAimDrag(event.movementX, event.movementY, event.shiftKey);
});
document.addEventListener("pointerlockchange", () => {
  if (document.pointerLockElement === canvas) {
    if (aimDrag?.mouse) aimDrag.locked = true;
    else document.exitPointerLock();
  } else if (aimDrag?.locked) {
    finishAimDrag(false);
  }
});
document.addEventListener("mouseup", (event) => {
  if (event.button === 0 && aimDrag?.mouse && document.pointerLockElement === canvas) finishAimDrag(true);
});
for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
  canvas.addEventListener(type, (event) => {
    if (aimDrag?.id !== event.pointerId) return;
    if (type === "lostpointercapture" && aimDrag.mouse && document.pointerLockElement === canvas) return;
    finishAimDrag(type === "pointerup");
  });
}
window.addEventListener("blur", () => finishAimDrag(false));
const cameraHint = document.querySelector("#camera-hint");
function setAimHint() {
  cameraHint.textContent = mouseInput.matches
    ? "Giữ chuột trái · Kéo ngang để ngắm · Kéo về sau rồi thả để đánh"
    : "Vuốt ngang để ngắm · Kéo thanh lực rồi thả để đánh";
}
mouseInput.addEventListener("change", setAimHint);
setAimHint();
globalThis.poolFineAim = () => {
  const delta = aimAdjustment;
  aimAdjustment = 0;
  return delta;
};

const tipSide = document.querySelector("#tip-side");
const tipTop = document.querySelector("#tip-top");
const tipPreview = document.querySelector("#tip-preview");
const tipDot = document.querySelector("#tip-dot");

function setTip(side, top) {
  const scale = Math.min(1, 82 / Math.hypot(side, top));
  tipSide.value = Math.trunc(side * scale);
  tipTop.value = Math.trunc(top * scale);
  tipDot.style.left = `${50 + Number(tipSide.value) / 2}%`;
  tipDot.style.top = `${50 - Number(tipTop.value) / 2}%`;
}
for (const slider of [tipSide, tipTop]) {
  slider.addEventListener("input", () => setTip(Number(tipSide.value), Number(tipTop.value)));
}
function positionTip(event) {
  const ball = tipPreview.getBoundingClientRect();
  setTip(
    ((event.clientX - ball.left) / ball.width - .5) * 200,
    (.5 - (event.clientY - ball.top) / ball.height) * 200,
  );
}
tipPreview.addEventListener("pointerdown", (event) => {
  tipPreview.setPointerCapture(event.pointerId);
  positionTip(event);
});
tipPreview.addEventListener("pointermove", (event) => {
  if (tipPreview.hasPointerCapture(event.pointerId)) positionTip(event);
});
document.querySelector("#tip-reset").addEventListener("click", () => setTip(0, 0));

const helpModal = document.querySelector("#help-modal");
const resultModal = document.querySelector("#result-modal");
const rematch = document.querySelector("#rematch");
let resultShown = false;
document.querySelector("#help").addEventListener("click", () => helpModal.showModal());
rematch.addEventListener("click", () => { globalThis.poolRestart = true; });
globalThis.poolSetResult = (label, ended, canRestart) => {
  if (!ended) {
    if (resultModal.open) resultModal.close();
    resultShown = false;
    return;
  }
  document.querySelector("#result-title").textContent = label;
  rematch.hidden = !canRestart;
  if (resultShown) return;
  resultShown = true;
  if (helpModal.open) helpModal.close();
  resultModal.showModal();
  requestAnimationFrame(() => {
    const score = [0, 1].map((seat) => document.querySelector(`#win-${seat}`).value);
    document.querySelector("#result-score").textContent = score.join(" – ");
  });
};

const lobby = document.querySelector("#lobby");
const versus = document.querySelector("#versus");
let versusTimer;
lobby.addEventListener("cancel", (event) => event.preventDefault());

function showPractice() {
  document.querySelector("#lobby-notice").textContent = "";
  document.querySelector("#lobby-practice").hidden = false;
}

function showVersus(first, second) {
  document.querySelector("#versus-first").textContent = first;
  document.querySelector("#versus-second").textContent = second;
  versus.hidden = false;
  clearTimeout(versusTimer);
  versusTimer = setTimeout(() => { versus.hidden = true; }, 1550);
}

document.querySelector("#start-practice").addEventListener("click", () => {
  lobby.close();
  showVersus("Người chơi 1", "Người chơi 2");
});
lobby.showModal();
const embedded = window.parent !== window && new URLSearchParams(location.search).has("frame_id");
if (embedded) {
  document.querySelector("#lobby-practice").hidden = true;
  document.querySelector("#lobby-notice").textContent = "Đang kết nối Discord…";
}
connect().catch(() => {
  identity.textContent = "Kết nối Discord thất bại · Chế độ tập";
  showPractice();
});
