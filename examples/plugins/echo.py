"""Protocol v1. Use binary streams to avoid the Windows console code page."""
import json
import sys

request = json.loads(sys.stdin.buffer.read())
if request["version"] != 1:
    sys.exit(1)
text = request.get("config", {}).get("prefix", "") + request["query"]
print(json.dumps({"items": [{"title": "Python Echo", "text": text}]}))
