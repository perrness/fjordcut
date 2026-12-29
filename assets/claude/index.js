// Claude Desktop supplies Node. Let the installed Fjordcut handle MCP directly,
// using the same codecs and speech models as the editor. Never invoke a shell.
const { spawn } = require("node:child_process");
const executable = require("./fjordcut.json");
const server = spawn(executable, ["mcp", "--desktop"], {
  stdio: "inherit",
  windowsHide: true,
});
server.on("error", () => {
  console.error("Cannot start Fjordcut. Reinstall the extension from Fjordcut → AI assistant.");
  process.exitCode = 1;
});
server.on("exit", (code) => { process.exitCode = code ?? 1; });
for (const signal of ["SIGINT", "SIGTERM"]) {
  process.once(signal, () => server.kill(signal));
}
