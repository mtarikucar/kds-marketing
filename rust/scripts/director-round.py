#!/usr/bin/env python3
"""One round of a workspace's operations director (ADR 0003), for a timer or a person to start.

    director-round.py --url http://localhost:8788/mcp --key-file <file with an API key> [--business "Ad"] [--again]

It opens Claude Code with that workspace's tools only: those that read, and the director's own. What it
prepares waits for the owner's yes in the panel. While a proposal still waits, or nothing new was
noticed, Claude is not opened (`--again` opens it anyway). `CLAUDE_BIN` names another program.
"""
import argparse
import json
import os
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request

PROMPT = """{who} operasyon direktörüsün. Bu zamanlanmış turun; soru soramazsın.
Önce jeeta_director_start aracını çağır, rehberini oku ve ona uy. Sonra Jeeta'nın okuyan araçlarıyla bu işin gerçek
kayıtlarına bak: ne satıyor, müşteri nereden geliyor, işler nerede bekliyor, para nerede kaçıyor. Öğrendiğini yaz.
Bugün bu işe en çok ne katacaksa onu hazırlayıp sahibinin onayına sun: tek bir şey, gerçek rakamlara dayanan, sahibinin
ekranda görünce hemen anlayacağı. Müşterinin adını, telefonunu ve mesajını önerinin yazısına koyma.
Sonunda ne fark ettiğini ve neyi neden seçtiğini en çok beş cümleyle yaz."""


class Mcp:
    def __init__(self, url, key):
        self.url, self.key, self.session, self.last = url, key, None, 0
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "director-round", "version": "1"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def send(self, message):
        headers = {"Authorization": f"Bearer {self.key}", "Content-Type": "application/json",
                   "Accept": "application/json, text/event-stream", "MCP-Protocol-Version": "2025-06-18"}
        if self.session:
            headers["Mcp-Session-Id"] = self.session
        with urllib.request.urlopen(urllib.request.Request(self.url, json.dumps(message).encode(), headers), timeout=120) as answer:
            self.session = answer.headers.get("Mcp-Session-Id") or self.session
            return answer.read().decode()

    def ask(self, method, params):
        self.last += 1
        text = self.send({"jsonrpc": "2.0", "id": self.last, "method": method, "params": params})
        for line in text.splitlines():
            data = line[5:].strip() if line.startswith("data:") else line.strip()
            if data.startswith("{") and "result" in (found := json.loads(data)):
                return found["result"]
        raise RuntimeError(f"{method}: {text[:300]}")

    def tools(self):
        tools, cursor = [], None
        while True:
            page = self.ask("tools/list", {"cursor": cursor} if cursor else {})
            tools += page["tools"]
            cursor = page.get("nextCursor")
            if not cursor:
                return tools

    def call(self, name):
        out = self.ask("tools/call", {"name": name, "arguments": {}})
        text = out["content"][0]["text"]
        if out.get("isError"):
            raise RuntimeError(f"{name}: {text[:300]}")
        return json.loads(text)


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("--url", required=True)
    args.add_argument("--key-file", required=True)
    args.add_argument("--business", default="")
    args.add_argument("--again", action="store_true")
    args = args.parse_args()
    with open(args.key_file, encoding="utf-8") as file:
        key = file.read().strip()
    try:
        jeeta = Mcp(args.url, key)
        now = jeeta.call("jeeta_director_start")
        tools = jeeta.tools()
    except (OSError, urllib.error.URLError, RuntimeError) as error:
        sys.exit(f"Jeeta did not answer: {error}")
    if now["waiting"] and not args.again:
        return print(f"{len(now['waiting'])} proposal(s) wait for the owner; Claude was not opened")
    if not any(f["status"] == "open" for f in now["findings"]) and not args.again:
        return print("nothing new was noticed; Claude was not opened")
    # Looking is open to it, changing anything is not: that is what a proposal is for.
    allowed = [t["name"] for t in tools
               if "[risk: READ]" in t["description"] or t["name"].startswith("jeeta_director_") and t["name"] != "jeeta_director_run"]
    with tempfile.TemporaryDirectory(prefix="director-round-") as work:
        config = os.path.join(work, "mcp.json")
        with open(os.open(config, os.O_CREAT | os.O_WRONLY, 0o600), "w", encoding="utf-8") as file:
            json.dump({"mcpServers": {"jeeta": {"type": "http", "url": args.url, "headers": {"Authorization": f"Bearer {key}"}}}}, file)
        who = f"{args.business} işletmesinin" if args.business else "Bu işletmenin"
        # ToolSearch is the one built-in tool left: Jeeta has too many tools to load at once.
        run = subprocess.run(
            [os.environ.get("CLAUDE_BIN", "claude"), "-p", PROMPT.format(who=who), "--mcp-config", config, "--strict-mcp-config",
             "--tools", "ToolSearch", "--allowedTools", ",".join(["ToolSearch", *(f"mcp__jeeta__{name}" for name in allowed)]),
             "--no-session-persistence"], cwd=work, timeout=40 * 60, check=False)
    waiting = Mcp(args.url, key).call("jeeta_director_start")["waiting"]
    print(f"{len(waiting)} proposal(s) wait for the owner")
    sys.exit(run.returncode)


if __name__ == "__main__":
    main()
