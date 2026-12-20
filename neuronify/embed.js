import { showLoading } from "./loading-tile.js";

const GLUE = "./neuronify.js";
const WASM = "./neuronify_bg.wasm";
const WASM_SIZE = 0;
const CONTROL_FLOW = "Using exceptions for control flow";

const style = document.createElement("style");
style.textContent = `
  :where(canvas[data-neuronify]) {
    display: block;
    width: 100%;
    height: 400px;
    outline: none;
  }
`;
document.head.prepend(style);

const COVER = `
  :host {
    display: block;
    position: relative;
  }
  .loading {
    --shadow: rgba(0, 0, 0, 0.16);
    position: absolute;
    display: grid;
    place-items: center;
    overflow: hidden;
    container-type: size;
    background: #f2f5fc;
    transition: opacity 250ms ease-out;
  }
  .loading.done {
    opacity: 0;
    pointer-events: none;
  }
  @media (prefers-color-scheme: dark) {
    .loading {
      --shadow: rgba(0, 0, 0, 0.38);
      background: #383a51;
    }
  }
`;

const TILE_SIZE = `
  .loading .tile {
    --size: min(100cqw - 48px, 300px, 52cqh);
    --unit: calc(var(--size) / 260);
  }
`;

const TILE = `
  <div class="tile">
    <canvas class="neuron"></canvas>
    <div class="icon"></div>
    <div class="panel">
      <div class="plot"><div class="window"><div class="inner"></div></div></div>
      <div class="status"><span>Loading</span><span class="percent">0 %</span></div>
    </div>
  </div>
`;

let tileStyle;
let compiled;
let downloaded = 0;
const tiles = new Set();

function report(fraction) {
  downloaded = fraction;
  for (const tile of tiles) tile.progress(fraction);
}

function counted(response) {
  if (!response.ok) throw new Error(`${response.status} ${response.statusText}`);
  const reader = response.body.getReader();
  let received = 0;
  const body = new ReadableStream({
    async pull(controller) {
      const { done, value } = await reader.read();
      if (done) {
        controller.close();
        return;
      }
      received += value.byteLength;
      report(received / WASM_SIZE);
      controller.enqueue(value);
    },
  });
  return new Response(body, { headers: { "Content-Type": "application/wasm" } });
}

function compile() {
  compiled ??= fetch(new URL(WASM, import.meta.url))
    .then((response) => WebAssembly.compileStreaming(counted(response)))
    .then((module) => {
      report(1);
      return module;
    });
  return compiled;
}

function cover(canvas) {
  const host = document.createElement("neuronify-embed");
  canvas.replaceWith(host);
  host.append(canvas);
  const root = host.attachShadow({ mode: "open" });
  root.innerHTML = `<style>${COVER}</style><slot></slot><div class="loading" aria-hidden="true"></div>`;
  const loading = root.querySelector(".loading");
  const place = () => {
    loading.style.left = `${canvas.offsetLeft}px`;
    loading.style.top = `${canvas.offsetTop}px`;
    loading.style.width = `${canvas.offsetWidth}px`;
    loading.style.height = `${canvas.offsetHeight}px`;
    loading.style.borderRadius = getComputedStyle(canvas).borderRadius;
  };
  const resized = new ResizeObserver(place);
  resized.observe(canvas);
  const watched = new MutationObserver(() => {
    switch (canvas.dataset.neuronifyState) {
      case "running":
        loading.classList.add("done");
        break;
      case "failed":
        loading.querySelector(".status span")?.replaceChildren("Could not start");
        break;
    }
  });
  watched.observe(canvas, { attributes: true, attributeFilter: ["data-neuronify-state"] });
  let tile = null;
  loading.addEventListener("transitionend", (event) => {
    if (event.target !== loading) return;
    tiles.delete(tile);
    resized.disconnect();
    watched.disconnect();
    loading.remove();
  });
  return () => {
    tileStyle ??= fetch(new URL("./loading-tile.css", import.meta.url)).then((response) => response.text());
    tileStyle.then((css) => {
      if (!loading.isConnected) return;
      root.prepend(Object.assign(document.createElement("style"), { textContent: css + TILE_SIZE }));
      loading.innerHTML = TILE;
      tile = showLoading(loading);
      tile.progress(downloaded);
      tiles.add(tile);
    });
  };
}

let previous = Promise.resolve();
let started = 0;

function start(canvas) {
  started += 1;
  const glue = new URL(`${GLUE}?canvas=${started}`, import.meta.url).href;
  compile().catch(() => {});
  previous = previous.then(async () => {
    try {
      const [{ default: init }, module] = await Promise.all([import(glue), compile()]);
      canvas.dataset.neuronifyApp = new URL("./", import.meta.url).href;
      canvas.dataset.neuronifyState = "starting";
      await init({ module_or_path: module });
    } catch (error) {
      if (!String(error).includes(CONTROL_FLOW)) {
        canvas.dataset.neuronifyState = "failed";
        console.error("Neuronify could not start", canvas, error);
      }
    }
  });
}

const showTile = new WeakMap();

const observer = new IntersectionObserver(
  (entries) => {
    for (const entry of entries.filter((entry) => entry.isIntersecting)) {
      observer.unobserve(entry.target);
      showTile.get(entry.target)?.();
      start(entry.target);
    }
  },
  { rootMargin: "200px" },
);

function observe() {
  for (const canvas of document.querySelectorAll("canvas[data-neuronify]:not([data-neuronify-state])")) {
    canvas.dataset.neuronifyState = "waiting";
    showTile.set(canvas, cover(canvas));
    observer.observe(canvas);
  }
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", observe);
} else {
  observe();
}
