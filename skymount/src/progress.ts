import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Progress = {
  done: boolean;
  filesLeft: number;
  filesDone: number;
  totalBytes: number;
  doneBytes: number;
  speed: number;
  drives: string[];
};

const $ = (id: string) => document.getElementById(id)!;

function fmtBytes(n: number): string {
  const u = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
  let i = 0;
  while (n >= 1000 && i < u.length - 1) {
    n /= 1024;
    i++;
  }
  return `${n.toLocaleString("ru-RU", { maximumFractionDigits: n >= 100 || i === 0 ? 0 : 1 })} ${u[i]}`;
}

function fmtTime(sec: number): string {
  if (!isFinite(sec) || sec <= 0) return "";
  if (sec < 60) return `${Math.ceil(sec)} с`;
  const m = Math.round(sec / 60);
  if (m < 60) return `${m} мин`;
  return `${Math.floor(m / 60)} ч ${m % 60} мин`;
}

const plural = (n: number, a: string, b: string, c: string) => {
  const m10 = n % 10, m100 = n % 100;
  return m10 === 1 && m100 !== 11 ? a : m10 >= 2 && m10 <= 4 && (m100 < 10 || m100 >= 20) ? b : c;
};

function render(p: Progress) {
  const card = $("card");
  card.classList.toggle("done", p.done);
  const total = p.filesDone + p.filesLeft;
  const where = p.drives.length ? ` · ${p.drives.join(", ")}` : "";
  const pct = p.totalBytes > 0 ? Math.min(100, (p.doneBytes / p.totalBytes) * 100) : p.done ? 100 : 0;
  ($("fill") as HTMLElement).style.width = `${pct}%`;
  if (p.done) {
    $("title").textContent = "Всё отправлено в облако";
    $("files").textContent = `${p.filesDone} ${plural(p.filesDone, "файл", "файла", "файлов")}${where}`;
    $("bytes").textContent = fmtBytes(p.totalBytes);
    $("speed").textContent = "";
    $("eta").textContent = "Можно выключать компьютер";
    return;
  }
  $("title").textContent = "Отправка в облако";
  $("files").textContent = `Файлов: ${p.filesDone} из ${total}${where}`;
  $("bytes").textContent = `${fmtBytes(p.doneBytes)} из ${fmtBytes(p.totalBytes)} (${Math.floor(pct)}%)`;
  $("speed").textContent = p.speed > 1024 ? `${fmtBytes(p.speed)}/с · ${Math.round((p.speed * 8) / 1e6)} Мбит/с` : "ожидание…";
  const left = p.speed > 1024 ? fmtTime((p.totalBytes - p.doneBytes) / p.speed) : "";
  $("eta").textContent = left ? `Осталось примерно ${left}` : "Не выключайте компьютер до конца отправки";
}

$("close").addEventListener("click", () => invoke("progress_dismiss"));
listen<Progress>("upload-progress", (e) => render(e.payload));
