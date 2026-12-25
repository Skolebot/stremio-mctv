"""Invented pages for the pictures."""
import http.server, os, socketserver
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'www'))
class H(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, '.webm': 'video/webm', '.svg': 'image/svg+xml'}
    def end_headers(self): self.send_header('Cache-Control', 'no-store'); super().end_headers()
    def translate_path(self, path):
        host = (self.headers.get('Host') or '').split(':')[0].split('.')[0]
        p = path.split('?')[0]
        if p == '/': p = f'/{host}.html'
        return super().translate_path(p)
class S(socketserver.ThreadingMixIn, http.server.HTTPServer): daemon_threads = True
S(('0.0.0.0', 80), H).serve_forever()
