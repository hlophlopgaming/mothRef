// SPDX-License-Identifier: GPL-3.0-or-later
import init, { read_board } from "./pkg/moth_web.js";

self.onmessage = async ({ data: file }) => {
  try {
    await init();
    const bytes = new Uint8Array(await file.arrayBuffer());
    self.postMessage({ board: JSON.parse(read_board(bytes)) });
  } catch (error) {
    self.postMessage({ error: String(error) });
  }
};
