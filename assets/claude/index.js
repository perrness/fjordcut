// Claude Desktop supplies Node. Let the installed Fjordcut handle MCP directly,
// using the same codecs and speech models as the editor. Never invoke a shell.
const { spawn } = require("node:child_process");
const executable = require("./fjordcut.json");
const server = spawn(executable, ["mcp", "--desktop"], {
  windowsHide: true,
});
// Claude's Node host delivers MCP over JS streams. Inheriting the host's
// file descriptors bypasses those streams and leaves initialize unanswered.
process.stdin.pipe(server.stdin);
server.stdout.pipe(process.stdout, { end: false });
server.stderr.pipe(process.stderr, { end: false });
server.stdin.on("error", (error) => {
  if (error.code !== "EPIPE") console.error(error.message);
});
server.on("error", () => {
  console.error("Cannot start Fjordcut. Reinstall the extension from Fjordcut → AI assistant.");
  process.exitCode = 1;
});
server.on("close", (code) => {
  process.stdin.unpipe(server.stdin);
  process.stdin.pause();
  process.exitCode = code ?? 1;
});
for (const signal of ["SIGINT", "SIGTERM"]) {
  process.once(signal, () => server.kill(signal));
}
