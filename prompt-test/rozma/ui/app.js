"use strict";
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const dialog = window.__TAURI__.dialog;
const $ = (id) => document.getElementById(id);
const MOST_ROWS = 2000;

let chosen = []; // Files and folders to pack.
let zip = null; // The ZIP that is open.
let busy = false;

const fileName = (path) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
const isZip = (path) => /\.zip$/i.test(path);

function size(bytes) {
  const units = ["bytes", "KB", "MB", "GB", "TB"];
  let unit = 0;
  if (bytes === 1) return "1 byte";
  while (bytes >= 1024 && unit < units.length - 1) {
    bytes /= 1024;
    unit += 1;
  }
  return `${unit ? bytes.toFixed(1) : bytes} ${units[unit]}`;
}

// Names come from strangers' ZIP files, so they are always shown as plain text.
function row(cells, kind = "td") {
  const line = document.createElement("tr");
  cells.forEach((text, index) => {
    const cell = document.createElement(kind);
    cell.textContent = text;
    if (index > 0) cell.className = "number";
    line.append(cell);
  });
  return line;
}

function say(text, good, list = []) {
  const box = $("result");
  box.replaceChildren(text);
  box.className = good ? "good" : "bad";
  box.hidden = !text;
  if (list.length) {
    const items = document.createElement("ul");
    for (const problem of list.slice(0, 200)) {
      const item = document.createElement("li");
      item.textContent = problem;
      items.append(item);
    }
    box.append(items);
  }
}

function show() {
  const something = zip !== null || chosen.length > 0;
  $("start").hidden = something;
  $("content").hidden = !something;
  $("working").hidden = !busy;
  $("pack-actions").hidden = busy || zip !== null || chosen.length === 0;
  $("zip-actions").hidden = busy || zip === null;
  for (const id of ["add-files", "add-folder", "open"]) $(id).disabled = busy;
  if (zip !== null || !something) return;
  $("title").textContent = "To pack";
  $("head").replaceChildren(row(["File or folder"], "th"));
  $("rows").replaceChildren(...chosen.map((path) => row([path])));
  $("more").textContent = "";
}

function add(paths) {
  if (!paths?.length) return;
  zip = null;
  chosen = [...new Set([...chosen, ...paths])];
  say("");
  show();
}

async function openZip(path) {
  try {
    const entries = await invoke("list", { zip: path });
    zip = path;
    chosen = [];
    const files = entries.filter((e) => !e.is_folder);
    const total = files.reduce((sum, e) => sum + e.size, 0);
    $("title").textContent = `${fileName(path)}: ${files.length} file(s), ${size(total)} unpacked`;
    $("head").replaceChildren(row(["Name", "Size", "In the ZIP"], "th"));
    $("rows").replaceChildren(...files.slice(0, MOST_ROWS).map((e) => row([e.name, size(e.size), size(e.packed)])));
    $("more").textContent = files.length > MOST_ROWS ? `And ${files.length - MOST_ROWS} more.` : "";
    say("");
  } catch (error) {
    say(`${fileName(path)} can't be opened. ${error}`, false);
  }
  show();
}

async function work(command, args, done) {
  if (busy) return;
  busy = true;
  say("");
  $("bar").value = 0;
  $("now").textContent = "Starting";
  $("stop").disabled = false;
  show();
  try {
    const result = await invoke(command, args);
    const left = result.problems.length;
    const text = `${done(result)}${left ? ` ${left} left out or damaged:` : ""}`;
    say(text, left === 0, result.problems);
  } catch (error) {
    say(String(error), false);
  }
  busy = false;
  show();
}

$("add-files").onclick = async () => add(await dialog.open({ multiple: true, title: "Files to pack" }));
$("add-folder").onclick = async () => add(await dialog.open({ directory: true, multiple: true, title: "Folder to pack" }));
$("open").onclick = async () => {
  const path = await dialog.open({ filters: [{ name: "ZIP", extensions: ["zip"] }] });
  if (path) await openZip(path);
};
$("clear").onclick = $("close").onclick = () => {
  chosen = [];
  zip = null;
  say("");
  show();
};
$("pack").onclick = async () => {
  const start = chosen[0].replace(/[\\/]+$/, "");
  const target = await dialog.save({ defaultPath: `${start}.zip`, filters: [{ name: "ZIP", extensions: ["zip"] }] });
  if (!target) return;
  await work("pack", { sources: chosen, target }, (r) => `Packed ${r.files} file(s), ${size(r.bytes)}, into ${target}.`);
};
$("unpack").onclick = async () => {
  const folder = await dialog.open({ directory: true, title: "Unpack into" });
  if (!folder) return;
  // A folder of its own, so that the files don't mix with others.
  const own = `${folder}\\${fileName(zip).replace(/\.zip$/i, "").replace(/[. ]+$/, "") || "Unpacked"}`;
  const args = { zip, folder: own, existing: $("existing").value };
  await work("unpack", args, (r) => `Unpacked ${r.files} file(s), ${size(r.bytes)}, into ${own}.`);
};
$("test").onclick = () => work("test_zip", { zip }, (r) => `Tested: ${r.files} file(s) are fine.`);
$("stop").onclick = () => {
  $("stop").disabled = true;
  $("now").textContent = "Stopping";
  void invoke("stop");
};

listen("progress", ({ payload: [done, total, name] }) => {
  $("bar").value = total ? done / total : 0;
  if (!$("stop").disabled) $("now").textContent = name;
});
window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(({ payload }) => {
  document.body.classList.toggle("over", payload.type === "over" || payload.type === "enter");
  if (payload.type !== "drop" || busy) return;
  if (payload.paths.length === 1 && isZip(payload.paths[0])) void openZip(payload.paths[0]);
  else add(payload.paths);
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && busy) $("stop").click();
  if (event.ctrlKey && event.key.toLowerCase() === "o" && !busy) {
    event.preventDefault();
    $("open").click();
  }
});
show();
