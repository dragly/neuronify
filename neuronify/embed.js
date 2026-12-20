const GLUE = "./neuronify.js";
const WASM = "./neuronify_bg.wasm";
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

let compiled;

function compile() {
  const url = new URL(WASM, import.meta.url);
  compiled ??= WebAssembly.compileStreaming(fetch(url)).catch(() =>
    fetch(url)
      .then((response) => response.arrayBuffer())
      .then((bytes) => WebAssembly.compile(bytes)),
  );
  return compiled;
}

let previous = Promise.resolve();
let started = 0;

function start(canvas) {
  started += 1;
  const glue = new URL(`${GLUE}?canvas=${started}`, import.meta.url).href;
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
        return;
      }
    }
    canvas.dataset.neuronifyState = "running";
  });
}

const observer = new IntersectionObserver(
  (entries) => {
    for (const entry of entries.filter((entry) => entry.isIntersecting)) {
      observer.unobserve(entry.target);
      start(entry.target);
    }
  },
  { rootMargin: "200px" },
);

function observe() {
  for (const canvas of document.querySelectorAll("canvas[data-neuronify]:not([data-neuronify-state])")) {
    canvas.dataset.neuronifyState = "waiting";
    observer.observe(canvas);
  }
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", observe);
} else {
  observe();
}
