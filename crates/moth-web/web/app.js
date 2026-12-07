// SPDX-License-Identifier: GPL-3.0-or-later
const byId = (id) => document.getElementById(id);
const canvas = byId("board");
const ctx = canvas.getContext("2d");
const fileInput = byId("file");
const viewer = byId("viewer");
const status = byId("status");
const controls = [byId("out"), byId("in"), byId("fit")];
const noteColors = ["#f0e7ce", "#f0d48a", "#f4b99e", "#cbdba0", "#a9e3ca", "#a8cff0", "#d0bff0", "#efbdda"];
const maxFileSize = 128 * 1024 * 1024;
const maxDecodedImages = 96;
const minZoom = 0.000001;
const maxZoom = 32;
const view = { x: 0, y: 0, scale: 1 };

let currentBoard;
let worker;
let request = 0;
let dragging;
let frame;
let fitMode = true;

function report(message) {
  status.textContent = message;
}

function requestDraw() {
  if (!frame) frame = requestAnimationFrame(draw);
}

function closeImage(entry) {
  if (entry.bitmap) entry.bitmap.close();
}

function loadVisibleImages(visible) {
  const { images, file } = currentBoard;
  const referenced = new Map(visible
    .filter((item) => item.content.kind === "image" && item.content.range)
    .map((item) => [item.content.id, item]));
  const wanted = new Map([...referenced.entries()].slice(0, maxDecodedImages));
  for (const [id, entry] of images) {
    if (!wanted.has(id) && !entry.pending) {
      closeImage(entry);
      images.delete(id);
    }
  }

  let pending = [...images.values()].filter((entry) => entry.pending).length;
  for (const [id, item] of wanted) {
    if (pending >= 4) break;
    if (images.has(id)) continue;
    const entry = { pending: true };
    images.set(id, entry);
    pending += 1;
    const [start, end] = item.content.range;
    const [, , width, height] = item.rect;
    const ratio = Math.min(1, 768 / Math.max(width, height));
    const blob = file.slice(start, end);
    // Size one axis to cap the decoded thumbnail without stretching the image.
    const options = width >= height
      ? { resizeWidth: Math.max(1, Math.round(width * ratio)) }
      : { resizeHeight: Math.max(1, Math.round(height * ratio)) };
    // A heavily cropped frame can have a very different aspect ratio from the
    // stored original. Keep both decoded dimensions bounded in that case.
    createImageBitmap(blob, options)
      .then(async (bitmap) => {
        if (Math.max(bitmap.width, bitmap.height) <= 768) return bitmap;
        try {
          const scale = 768 / Math.max(bitmap.width, bitmap.height);
          return await createImageBitmap(bitmap, {
            resizeWidth: Math.max(1, Math.round(bitmap.width * scale)),
            resizeHeight: Math.max(1, Math.round(bitmap.height * scale)),
          });
        } finally {
          bitmap.close();
        }
      })
      .then((bitmap) => {
        if (images === currentBoard.images) entry.bitmap = bitmap;
        else bitmap.close();
      })
      .catch(() => { entry.failed = true; })
      .finally(() => {
        entry.pending = false;
        requestDraw();
      });
  }
}

function rgb([r, g, b]) {
  return "rgb(" + r + " " + g + " " + b + ")";
}

function placeholder(label, width, height) {
  ctx.fillStyle = "#29343e";
  ctx.fillRect(0, 0, width, height);
  ctx.fillStyle = "#c8d6df";
  ctx.font = Math.max(1, Math.min(17, height / 3)) + "px system-ui";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(label, width / 2, height / 2, width * .85);
}

function drawNote(content, width, height) {
  if (content.card) {
    ctx.fillStyle = noteColors[content.color] ?? noteColors[0];
    ctx.fillRect(0, 0, width, height);
  }
  ctx.fillStyle = content.card ? "#242728" : "#f1f3f5";
  ctx.font = content.size + "px system-ui";
  ctx.textBaseline = "top";
  const padding = content.size * (content.wrap ? .5 : .25);
  const maxWidth = Math.max(1, width - padding * 2);
  let y = padding;
  for (const line of content.text.split("\n")) {
    let chunks = [line];
    if (content.wrap && ctx.measureText(line).width > maxWidth) {
      chunks = [];
      let row = "";
      for (const word of line.split(/\s+/)) {
        const next = row ? row + " " + word : word;
        if (row && ctx.measureText(next).width > maxWidth) {
          chunks.push(row);
          row = word;
        } else {
          row = next;
        }
      }
      chunks.push(row);
    }
    for (const chunk of chunks) {
      if (y >= height) return;
      ctx.fillText(chunk, padding, y, maxWidth);
      y += content.size * 1.24;
    }
  }
}

function drawItem(item) {
  const [x, y, width, height] = item.rect;
  const content = item.content;
  ctx.save();
  ctx.translate(x + width / 2, y + height / 2);
  ctx.rotate(item.rotation);
  ctx.translate(-width / 2, -height / 2);
  ctx.globalAlpha = item.opacity;
  if (content.kind !== "group") {
    ctx.beginPath();
    ctx.rect(0, 0, width, height);
    ctx.clip();
  }
  switch (content.kind) {
    case "image": {
      const entry = currentBoard.images.get(content.id);
      if (!entry?.bitmap) {
        placeholder(entry?.failed || !content.range ? "Image unavailable" : "Image", width, height);
        break;
      }
      const bitmap = entry.bitmap;
      const scale = Math.max(width / bitmap.width, height / bitmap.height) * content.scale;
      ctx.translate(width / 2, height / 2);
      ctx.rotate(content.angle);
      ctx.translate(content.offset[0] * width, content.offset[1] * height);
      ctx.scale(item.flip[0] ? -1 : 1, item.flip[1] ? -1 : 1);
      if (content.grayscale) ctx.filter = "grayscale(1)";
      const w = bitmap.width * scale;
      const h = bitmap.height * scale;
      ctx.drawImage(bitmap, -w / 2, -h / 2, w, h);
      break;
    }
    case "pdf":
      placeholder("PDF · Page " + content.page, width, height);
      break;
    case "note":
      drawNote(content, width, height);
      break;
    case "group":
      ctx.fillStyle = content.color ? rgb(content.color) : "#586e85";
      ctx.globalAlpha *= .23;
      ctx.fillRect(0, 0, width, height);
      ctx.globalAlpha = item.opacity;
      ctx.fillStyle = "#c9d6e0";
      ctx.font = "17px system-ui";
      ctx.textBaseline = "top";
      ctx.fillText(content.title, 10, 7, Math.max(1, width - 20));
      break;
    case "stroke":
      ctx.translate(item.flip[0] ? width : 0, item.flip[1] ? height : 0);
      ctx.scale(item.flip[0] ? -1 : 1, item.flip[1] ? -1 : 1);
      ctx.beginPath();
      for (const [index, [px, py]] of content.points.entries()) {
        if (index === 0) ctx.moveTo(px * width, py * height);
        else ctx.lineTo(px * width, py * height);
      }
      ctx.strokeStyle = rgb(content.color);
      ctx.lineWidth = content.width;
      ctx.lineJoin = "round";
      ctx.lineCap = "round";
      ctx.stroke();
      break;
    case "gamut": {
      const row = height * .32;
      ctx.fillStyle = "#25313a";
      ctx.fillRect(0, 0, width, height);
      let left = 0;
      const total = content.colors.reduce((sum, [, share]) => sum + share, 0);
      for (const [color, share] of content.colors) {
        const part = total ? width * share / total : 0;
        ctx.fillStyle = rgb(color);
        ctx.fillRect(left, height - row, part, row);
        left += part;
      }
      break;
    }
  }
  ctx.restore();
}

function draw() {
  frame = undefined;
  const width = canvas.clientWidth;
  const height = canvas.clientHeight;
  const density = Math.min(devicePixelRatio || 1, 2);
  const rasterWidth = Math.round(width * density);
  const rasterHeight = Math.round(height * density);
  if (canvas.width !== rasterWidth) canvas.width = rasterWidth;
  if (canvas.height !== rasterHeight) canvas.height = rasterHeight;
  ctx.resetTransform();
  ctx.clearRect(0, 0, rasterWidth, rasterHeight);
  if (!currentBoard) return;
  const visible = currentBoard.items.filter(({ bounds: [left, top, w, h] }) =>
    left * view.scale + view.x <= width && (left + w) * view.scale + view.x >= 0 &&
    top * view.scale + view.y <= height && (top + h) * view.scale + view.y >= 0);
  loadVisibleImages(visible);
  ctx.setTransform(view.scale * density, 0, 0, view.scale * density, view.x * density, view.y * density);
  for (const item of visible) drawItem(item);
  byId("zoom").textContent = Math.max(.001, Number((view.scale * 100).toPrecision(3))) + "%";
}

function fit() {
  const bounds = currentBoard?.bounds;
  if (!bounds) return;
  const [x, y, width, height] = bounds;
  view.scale = Math.min(maxZoom, canvas.clientWidth * .85 / width, canvas.clientHeight * .8 / height);
  view.x = (canvas.clientWidth - width * view.scale) / 2 - x * view.scale;
  view.y = (canvas.clientHeight - height * view.scale) / 2 - y * view.scale;
  fitMode = true;
  requestDraw();
}

function zoom(multiplier, x = canvas.clientWidth / 2, y = canvas.clientHeight / 2) {
  if (!currentBoard?.bounds) return;
  const next = Math.min(maxZoom, Math.max(minZoom, view.scale * multiplier));
  view.x = x - (x - view.x) * next / view.scale;
  view.y = y - (y - view.y) * next / view.scale;
  view.scale = next;
  fitMode = false;
  requestDraw();
}

function showBoard(file, data) {
  if (currentBoard) {
    for (const entry of currentBoard.images.values()) closeImage(entry);
  }
  currentBoard = { ...data, file, images: new Map() };
  byId("file-name").textContent = file.name;
  byId("empty").hidden = !!data.bounds;
  byId("empty").querySelector("h1").textContent = data.bounds ? "" : "This board is empty";
  byId("empty").querySelector("p").textContent = data.bounds ? "" : "Open another .moth file to continue.";
  for (const button of controls) button.disabled = !data.bounds;
  const count = data.items.length;
  const pdfPages = data.items.filter((item) => item.content.kind === "pdf").length;
  report(count + (count === 1 ? " item" : " items") + " · Read only" +
    (pdfPages ? " · PDF pages shown as placeholders" : "") +
    (data.recovered ? " · Recovered last committed checkpoint" : ""));
  fit();
  requestDraw();
}

function openFile(file, ticket = ++request) {
  worker?.terminate();
  if (file.size > maxFileSize) {
    report("This preview supports .moth files up to 128 MB.");
    return;
  }
  report("Reading " + file.name + "…");
  const reader = new Worker(new URL("./worker.js", import.meta.url), { type: "module" });
  worker = reader;
  function finish(data) {
    reader.terminate();
    if (ticket !== request) return;
    if (data.error) report("Could not open board. " + data.error);
    else showBoard(file, data.board);
  }
  reader.onmessage = ({ data }) => finish(data);
  reader.onerror = () => finish({ error: "The browser worker could not start." });
  reader.postMessage(file);
}

byId("open").onclick = () => fileInput.click();
fileInput.onchange = () => {
  if (fileInput.files[0]) openFile(fileInput.files[0]);
  fileInput.value = "";
};
byId("sample").onclick = async () => {
  const ticket = ++request;
  report("Loading example…");
  try {
    const response = await fetch("./example.moth");
    if (!response.ok) throw new Error();
    const file = new File([await response.blob()], "Example board.moth");
    if (ticket === request) openFile(file, ticket);
  } catch {
    if (ticket === request) report("Could not load the example board.");
  }
};
byId("in").onclick = () => zoom(1.25);
byId("out").onclick = () => zoom(.8);
byId("fit").onclick = fit;

viewer.ondragover = (event) => {
  if (!event.dataTransfer.types.includes("Files")) return;
  event.preventDefault();
  viewer.classList.add("drag-over");
};
viewer.ondragleave = (event) => {
  if (!viewer.contains(event.relatedTarget)) viewer.classList.remove("drag-over");
};
viewer.ondrop = (event) => {
  event.preventDefault();
  viewer.classList.remove("drag-over");
  const file = event.dataTransfer.files[0];
  if (file) openFile(file);
};
canvas.onpointerdown = (event) => {
  if (!currentBoard?.bounds || event.button !== 0 || dragging) return;
  dragging = { id: event.pointerId, x: event.clientX - view.x, y: event.clientY - view.y };
  canvas.setPointerCapture(event.pointerId);
};
canvas.onpointermove = (event) => {
  if (dragging?.id !== event.pointerId) return;
  fitMode = false;
  view.x = event.clientX - dragging.x;
  view.y = event.clientY - dragging.y;
  requestDraw();
};
canvas.onlostpointercapture = () => { dragging = undefined; };
canvas.addEventListener("wheel", (event) => {
  event.preventDefault();
  const bounds = canvas.getBoundingClientRect();
  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? bounds.height : 1;
  zoom(Math.exp(-Math.max(-200, Math.min(200, event.deltaY * unit)) * .003),
    event.clientX - bounds.left, event.clientY - bounds.top);
}, { passive: false });
canvas.onkeydown = (event) => {
  if (!currentBoard?.bounds) return;
  const moves = { ArrowLeft: [40, 0], ArrowRight: [-40, 0], ArrowUp: [0, 40], ArrowDown: [0, -40] };
  const delta = moves[event.key];
  if (delta) {
    view.x += delta[0];
    view.y += delta[1];
    fitMode = false;
    requestDraw();
  } else if (event.key === "+" || event.key === "=") zoom(1.25);
  else if (event.key === "-") zoom(.8);
  else if (event.key === "0") fit();
  else return;
  event.preventDefault();
};
new ResizeObserver(() => {
  if (fitMode) fit();
  requestDraw();
}).observe(viewer);
