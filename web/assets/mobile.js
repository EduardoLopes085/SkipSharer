const refresh = document.getElementById("refresh");
const search = document.getElementById("search");
const searchRow = document.getElementById("search-row");
const status = document.getElementById("status");
const files = document.getElementById("files");
const count = document.getElementById("count");
const units = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 1 });
let items = [];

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
    const details = document.createElement("span");
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = item.name;
    const length = document.createElement("span");
    length.className = "size";
    length.textContent = size(item.size);
    const action = document.createElement("span");
    action.className = "action";
    action.textContent = "Baixar";
    details.append(name, length);
    link.append(details, action);
    row.append(link);
    rows.append(row);
  }
  files.replaceChildren(rows);
  files.hidden = matches.length === 0;
  searchRow.hidden = items.length === 0;
  count.textContent = `${matches.length} ${matches.length === 1 ? "arquivo" : "arquivos"}`;
  message(
    items.length === 0
      ? "Nenhum arquivo está compartilhado."
      : matches.length === 0
        ? "Nenhum arquivo corresponde à busca."
        : "",
  );
}

async function load() {
  refresh.disabled = true;
  searchRow.hidden = true;
  files.hidden = true;
  files.replaceChildren();
  items = [];
  message("Conectando ao PC…");
  try {
    const response = await fetch("/api/files", {
      cache: "no-store",
      credentials: "same-origin",
    });
    if (response.status === 401) {
      message("Abra um link de pareamento novo gerado no SkipSharer do PC.");
    } else if (response.ok) {
      items = await response.json();
      render();
    } else {
      message("A biblioteca está indisponível. Tente atualizar em instantes.");
    }
  } catch {
    message("Sem conexão com o PC. Confira a rede e toque em Atualizar.");
  } finally {
    refresh.disabled = false;
  }
}

search.addEventListener("input", render);
refresh.addEventListener("click", load);
window.addEventListener("pageshow", load);
