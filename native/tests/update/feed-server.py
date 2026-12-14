"""The test feed of native-update.ps1: serves a folder on 127.0.0.1 and
writes one line for every request (method, path, User-Agent) to a log, so
the test can tell whether a copy asked the feed at all (Off makes no
request, D72).

    python feed-server.py <port> <folder> <log>
"""

import functools
import http.server
import sys

port, folder, log = int(sys.argv[1]), sys.argv[2], sys.argv[3]


class Handler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, format, *args):
        # Opened for each line, so the test can read the log at any time.
        with open(log, "a", encoding="utf-8") as out:
            agent = self.headers.get("User-Agent", "") if self.headers else ""
            out.write(f"{self.command} {self.path} {agent}\n")


server = http.server.ThreadingHTTPServer(
    ("127.0.0.1", port), functools.partial(Handler, directory=folder)
)
server.serve_forever()
