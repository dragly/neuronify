import { showLoading } from "./loading-tile.js";

export default function () {
  const loading = showLoading(document.getElementById("loading"));
  return {
    onProgress({ current, total }) {
      loading.progress(current / total);
    },
  };
}
