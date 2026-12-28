"""Synthetic site for the WebKit and embedded browser tests on loopback."""

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class Fixture(BaseHTTPRequestHandler):
    def page(self, html, cookie=False):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        if cookie:
            self.send_header("Set-Cookie", "fixture=alive; HttpOnly; Max-Age=3600; Path=/")
        self.end_headers()
        self.wfile.write(html.encode())

    def do_GET(self):
        session = "fixture=alive" in self.headers.get("Cookie", "")
        if self.path in ("/", "/form"):
            self.page("""<body>
                <form method=post><input type=password name=field autofocus style="width:90%;height:100px"></form>
                <script>
                  localStorage.setItem('test', 'saved')
                  const field = document.querySelector('input')
                  let clicked = false
                  function markFocus() {
                    const ready = document.hasFocus() && document.activeElement === field
                    document.body.style.background = !ready ? '#dbd8ee' : clicked ? '#bfdee9' : '#bddaff'
                    if (ready && location.pathname === '/form') fetch('/focused')
                  }
                  field.addEventListener('click', () => { clicked = true; markFocus() })
                  for (const event of ['focus', 'blur', 'focusin', 'focusout'])
                    addEventListener(event, markFocus)
                  markFocus()
                </script></body>""", cookie=True)
        elif self.path == "/seed":
            self.page("""<title>Original tab</title><script>
                localStorage.setItem('test', 'saved')
                addEventListener('storage', e => {
                    if (e.key === 'second' && e.newValue === 'opened') fetch('/shared-tab')
                })
                fetch('/ready')
                </script>""", cookie=True)
        elif self.path == "/tab" and session:
            self.page("""<title>Profile check</title>
                <style>
                  body { font: 16px system-ui; padding: 0 20px; margin: 12vh auto; max-width: 30em; color: #172e43 }
                  p { display: flex; justify-content: space-between; gap: .75em; border-bottom: 1px solid #dfe5eb; padding: 1em 0 }
                  strong { color: #0a7650 }
                </style>
                <small>Herdr browser test on localhost</small>
                <h1>Profile check</h1>
                <p>Cookie from the first tab <strong>Received</strong></p>
                <p>Local storage from the first tab <strong id="status">Missing</strong></p>
                <script>
                if (localStorage.getItem('test') === 'saved') {
                    document.getElementById('status').textContent = 'Found'
                    localStorage.setItem('second', 'opened')
                    fetch('/restored')
                }
                </script>""")
        elif self.path == "/next" and session:
            self.page("""<body style="background:#bddac0">Welcome back
                <script>if(localStorage.getItem('test')==='saved') fetch('/restored')</script></body>""")
        elif self.path == "/navigation":
            self.page('<body style="background:#d9d4f5">Navigate back</body>')
        elif self.path == "/after" and not session:
            self.page("""<script>if(localStorage.getItem('test')===null) fetch('/cleared')</script>""")
        else:
            self.page("Done")
            if self.path in ("/ready", "/shared-tab", "/focused") and session:
                Path(self.path[1:]).touch()
            if self.path == "/restored" and session:
                Path("restored").touch()
            if self.path == "/cleared" and not session:
                Path("cleared").touch()

    def do_POST(self):
        if self.rfile.read(int(self.headers["Content-Length"])) == b"field=syntheticzebralemon":
            Path("submitted").touch()
        self.page('<body style="background:#bddac0">Native fixture accepted</body>')

    def log_message(self, *args):
        pass


with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
    print(server.server_port)
    server.timeout = 0.5
    while not Path("cleared").exists():
        server.handle_request()
