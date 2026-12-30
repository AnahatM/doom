// Talks to `doom lsp` over its input and output. Nothing here needs VS Code, so it can be tried with node.
"use strict";

const { spawn } = require("child_process");

const HEADER = Buffer.from("\r\n\r\n");
/** More than any answer needs. Something that sends more is not the doom command. */
const MOST = 64 * 1024 * 1024;

class Server {
  /** `told` gets each message that nobody asked for, and `ended` is called once, when the server is gone. */
  constructor(program, told, ended) {
    this.told = told;
    this.ended = ended;
    this.waiting = new Map();
    this.next = 1;
    this.rest = Buffer.alloc(0);
    this.running = true;
    this.child = spawn(program, ["lsp"], { windowsHide: true, stdio: ["pipe", "pipe", "ignore"] });
    this.child.on("error", () => this.end());
    this.child.on("exit", () => this.end());
    this.child.stdin.on("error", () => this.end());
    this.child.stdout.on("data", (chunk) => this.read(chunk));
    this.ready = this.request("initialize", { processId: process.pid, rootUri: null, capabilities: {} }).then((answer) => {
      if (answer) this.tell("initialized", {});
      return answer !== null;
    });
  }

  end() {
    if (!this.running) return;
    this.running = false;
    for (const answer of this.waiting.values()) answer(null);
    this.waiting.clear();
    this.child.kill();
    this.ended();
  }

  read(chunk) {
    this.rest = Buffer.concat([this.rest, chunk]);
    for (;;) {
      const head = this.rest.indexOf(HEADER);
      if (head < 0) return;
      const length = Number(/^Content-Length: (\d+)$/im.exec(this.rest.toString("latin1", 0, head))?.[1] ?? NaN);
      if (!(length <= MOST)) return this.end();
      const start = head + HEADER.length;
      if (this.rest.length < start + length) return;
      const body = this.rest.toString("utf8", start, start + length);
      this.rest = this.rest.subarray(start + length);
      let message;
      try {
        message = JSON.parse(body);
      } catch {
        return this.end();
      }
      const answer = this.waiting.get(message.id);
      this.waiting.delete(message.id);
      if (answer) answer(message.result ?? null);
      else if (message.method) this.told(message.method, message.params);
    }
  }

  send(message) {
    if (!this.running) return;
    const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", ...message }), "utf8");
    this.child.stdin.write(Buffer.concat([Buffer.from(`Content-Length: ${body.length}\r\n\r\n`), body]));
  }

  tell(method, params) {
    this.send({ method, params });
  }

  /** The result, or null if there is none or the server is gone. */
  request(method, params) {
    if (!this.running) return Promise.resolve(null);
    const id = this.next++;
    return new Promise((resolve) => {
      this.waiting.set(id, resolve);
      this.send({ id, method, params });
    });
  }

  async stop() {
    this.ended = () => {};
    // It answers at once. If it does not, it is stopped all the same.
    await Promise.race([this.request("shutdown", null), new Promise((resolve) => setTimeout(resolve, 1000))]);
    this.tell("exit", null);
    setTimeout(() => this.end(), 500).unref();
  }
}

module.exports = { Server };
