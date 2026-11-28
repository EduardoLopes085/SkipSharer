const refresh = document.getElementById("refresh");
const search = document.getElementById("search");
const searchRow = document.getElementById("search-row");
const status = document.getElementById("status");
const files = document.getElementById("files");
const count = document.getElementById("count");
const title = document.getElementById("title");
const pairStart = document.getElementById("pair-start");
const startPairing = document.getElementById("start-pairing");
const pairForm = document.getElementById("pair-form");
const pin = document.getElementById("pin");
const pairButton = pairForm.querySelector("button");
const pairStatus = document.getElementById("pair-status");
const units = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 1 });
let items = [];
let paired = false;
let loading = false;
let pairingStarted = false;

const fileTypes = [
  [
    "Imagem",
    new Set(["jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "svg"]),
  ],
  ["Vídeo", new Set(["mp4", "mov", "mkv", "webm", "avi"])],
  ["Áudio", new Set(["mp3", "m4a", "flac", "wav", "ogg"])],
  ["Documento", new Set(["txt", "pdf", "doc", "docx", "odt"])],
  ["Planilha", new Set(["csv", "xls", "xlsx", "ods"])],
  ["Compactado", new Set(["zip", "rar", "7z", "gz", "tar"])],
];

function size(bytes) {
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1_000_000) return `${units.format(bytes / 1000)} kB`;
  if (bytes < 1_000_000_000) return `${units.format(bytes / 1_000_000)} MB`;
  return `${units.format(bytes / 1_000_000_000)} GB`;
}

function message(text) {
  status.textContent = text;
  status.hidden = !text;
}

function render() {
  const query = search.value.trim().toLocaleLowerCase("pt-BR");
  const matches = items.filter((item) =>
    item.name.toLocaleLowerCase("pt-BR").includes(query),
  );
  const rows = document.createDocumentFragment();
  for (const item of matches) {
    const row = document.createElement("li");
    const link = document.createElement("a");
    link.className = "file";
    link.href = `/download/${encodeURIComponent(item.id)}`;
    const extension = item.name
      .match(/\.([a-z0-9]{1,7})$/i)?.[1]
      ?.toLowerCase();
    const type =
      fileTypes.find(([, formats]) => formats.has(extension))?.[0] ?? "Arquivo";
    const preview = document.createElement("span");
    preview.className = "preview";
    preview.setAttribute("aria-hidden", "true");
    preview.textContent =
      extension && extension.length <= 4 ? extension.toUpperCase() : "ARQ";
    if (item.thumb) {
      const image = document.createElement("img");
      image.alt = "";
      image.loading = "lazy";
      image.decoding = "async";
      image.addEventListener("load", () => (image.dataset.ready = ""), {
        once: true,
      });
      image.addEventListener("error", () => image.remove(), { once: true });
      image.src = `/thumb/${encodeURIComponent(item.id)}`;
      preview.append(image);
    }
    const details = document.createElement("span");
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = item.name;
    const length = document.createElement("span");
    length.className = "size";
    length.textContent = `${type} · ${size(item.size)}`;
    const action = document.createElement("span");
    action.className = "action";
    action.textContent = "Baixar";
    details.append(name, length);
    link.append(preview, details, action);
    row.append(link);
    rows.append(row);
  }
  files.replaceChildren(rows);
  files.hidden = matches.length === 0;
  searchRow.hidden = items.length === 0;
  count.textContent = `${matches.length} ${matches.length === 1 ? "arquivo" : "arquivos"} · ${size(matches.reduce((total, item) => total + item.size, 0))}`;
  message(
    items.length === 0
      ? "Nenhum arquivo está compartilhado."
      : matches.length === 0
        ? "Nenhum arquivo corresponde à busca."
        : "",
  );
}

async function load() {
  if (loading) return;
  loading = true;
  refresh.disabled = true;
  try {
    const response = await fetch("/api/files", {
      cache: "no-store",
      credentials: "same-origin",
    });
    if (response.status === 401) {
      paired = false;
      items = [];
      search.value = "";
      render();
      title.textContent = "Parear este aparelho";
      refresh.hidden = true;
      pairStart.hidden = pairingStarted;
      pairForm.hidden = !pairingStarted;
      message("");
    } else if (response.ok) {
      const next = await response.json();
      const changed =
        items.length !== next.length ||
        next.some(
          (item, index) =>
            item.id !== items[index].id ||
            item.name !== items[index].name ||
            item.size !== items[index].size ||
            item.thumb !== items[index].thumb,
        );
      pairForm.hidden = true;
      pairStart.hidden = true;
      pairingStarted = false;
      pin.value = "";
      title.textContent = "Arquivos compartilhados";
      refresh.hidden = false;
      items = next;
      if (changed || !paired || !status.hidden) render();
      paired = true;
    } else {
      refresh.hidden = false;
      message("A biblioteca está indisponível. Tente atualizar em instantes.");
    }
  } catch {
    refresh.hidden = false;
    message("Sem conexão com o PC. Confira a rede e toque em Atualizar.");
  } finally {
    loading = false;
    refresh.disabled = false;
  }
}

startPairing.addEventListener("click", () => {
  pairingStarted = true;
  pairStart.hidden = true;
  pairForm.hidden = false;
  pin.focus();
});

pairForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  pairButton.disabled = true;
  pairStatus.textContent = "";
  try {
    const response = await fetch("/pair", {
      headers: { "X-SkipSharer-PIN": pin.value },
      cache: "no-store",
      credentials: "same-origin",
      mode: "same-origin",
    });
    if (response.status === 204) {
      await load();
      if (paired) title.focus();
    } else if (response.status === 401) {
      pairStatus.textContent =
        "Código inválido ou vencido. Confira o código atual no PC.";
      pin.select();
    } else {
      pairStatus.textContent = "Não foi possível parear. Tente em instantes.";
    }
  } catch {
    pairStatus.textContent = "Sem conexão com o PC. Confira a rede.";
  } finally {
    pairButton.disabled = false;
  }
});

search.addEventListener("input", render);
refresh.addEventListener("click", load);
window.addEventListener("pageshow", load);
document.addEventListener("visibilitychange", () => {
  if (!document.hidden && paired) void load();
});
window.setInterval(() => {
  if (!document.hidden && paired) void load();
}, 10_000);
