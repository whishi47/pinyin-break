import hashlib
import html
import http.client
import re
import ssl
from contextlib import closing
from urllib.parse import urlparse
from urllib.request import urlopen


dashboard = urlopen("http://127.0.0.1:8765/", timeout=8).read().decode("utf-8")
match = re.search(r'spellcheck="false">(.*?)</textarea>', dashboard)
if match is None:
    raise RuntimeError("The dashboard did not return a device pairing code.")
endpoint, fingerprint, token = html.unescape(match.group(1)).split("|")
host = urlparse(endpoint)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
context.check_hostname = False
context.verify_mode = ssl.CERT_NONE
context.minimum_version = ssl.TLSVersion.TLSv1_2


def check(headers, expected):
    with closing(http.client.HTTPSConnection(host.hostname, host.port, context=context, timeout=8)) as connection:
        connection.connect()
        raw = connection.sock.getpeercert(binary_form=True)
        if hashlib.sha256(raw).hexdigest() != fingerprint:
            raise RuntimeError("The live endpoint did not match the pinned certificate.")
        connection.request("GET", "/files/" + "0" * 64, headers=headers)
        answer = connection.getresponse()
        if answer.status != expected:
            raise RuntimeError("Unexpected HTTPS status " + str(answer.status))
        answer.read()


check({}, 401)
check({"Authorization": "Bearer " + token}, 404)
print("Dashboard HTTP 200; public HTTPS certificate matches pairing; unauthenticated request rejected; valid pairing accepted.")
