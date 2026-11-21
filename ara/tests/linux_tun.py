"""Linux acceptance test. Run in a fresh network and mount namespace as root."""

import itertools
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import uuid


def run(*args, **kwargs):
    return subprocess.run(args, text=True, capture_output=True, timeout=20, **kwargs)


def check(*args, **kwargs):
    result = run(*args, **kwargs)
    if result.returncode:
        raise AssertionError(f"{args[0]} exited {result.returncode}: {result.stderr}")
    return result.stdout.strip()


def eventually(observe, timeout=35):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = observe()
        if value:
            return value
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting for {observe.__name__}")


def stop(process):
    if process.poll() is None:
        process.terminate()
        process.wait(timeout=5)


def validate(ara, server, root):
    processes = []
    namespaces = []
    prefix = "ara-" + uuid.uuid4().hex[:8]
    access = root / "access-file.json"
    state = root / "state.json"
    password = "local-test-only"
    observer = dict(os.environ, HOME=str(root / "observer"))

    def start(*args, log, env=None):
        with (root / log).open("w") as output:
            proc = subprocess.Popen(args, cwd=root, env=env, stdout=output, stderr=subprocess.STDOUT)
        processes.append(proc)
        return proc

    def service():
        return start(server, "--state", state, "--tls", "--port", "23947", log="server.txt")

    def in_node(index, *args):
        return ("ip", "netns", "exec", namespaces[index - 1], *args)

    def launch(index, *room_args):
        return start(
            *in_node(index, ara, "up", "--access", access, "--identity", root / f"key{index}",
                     "--nickname", f"node{index}", "--port", "23947", "--tcp-port", "23947",
                     "--password", password, *room_args),
            log=f"client{index}.txt",
            env=dict(os.environ, HOME=str(root / f"profile{index}"), RUST_LOG="debug"),
        )

    def vip(index):
        output = run(*in_node(index, "ip", "-j", "-4", "addr", "show", "dev", "ara"))
        if output.returncode == 0:
            return json.loads(output.stdout)[0]["addr_info"][0]["local"]
        return None

    def rooms():
        return check(ara, "rooms", "--access", access, cwd=root, env=observer)

    def ping(source, target):
        return run(*in_node(source, "ping", "-n", "-c", "1", "-W", "1", target)).returncode == 0

    def every_route(indices):
        for source, target in itertools.permutations(indices, 2):
            eventually(lambda: ping(source, addresses[target]))

    def offline(index, peer_address, peer_key, peer_vip, own_vip):
        return start(
            *in_node(index, ara, "ip-connect", "--peer", peer_address, "--peer-key",
                     peer_key, "--peer-virtual-ip", peer_vip, "--virtual-ip", own_vip),
            log=f"offline{index}.txt",
            env=dict(os.environ, HOME=str(root / f"offline{index}")),
        )

    try:
        links = json.loads(check("ip", "-j", "link", "show"))
        assert [link["ifname"] for link in links] == ["lo"], "run inside a fresh network namespace"
        check("ip", "link", "set", "lo", "up")
        check("ip", "link", "add", "arabr", "type", "bridge")
        check("ip", "addr", "add", "198.18.0.1/24", "dev", "arabr")
        check("ip", "link", "set", "arabr", "up")
        for i in range(1, 5):
            ns = f"{prefix}-{i}"
            check("ip", "netns", "add", ns)
            namespaces.append(ns)
            check("ip", "link", "add", f"v{i}", "type", "veth", "peer", "name", "lan", "netns", ns)
            check("ip", "link", "set", f"v{i}", "master", "arabr")
            check("ip", "link", "set", f"v{i}", "up")
            check(*in_node(i, "ip", "link", "set", "lo", "up"))
            check(*in_node(i, "ip", "addr", "add", f"198.18.0.{10+i}/24", "dev", "lan"))
            check(*in_node(i, "ip", "link", "set", "lan", "up"))

        check(server, "--state", state, "gen-access", "--server", "198.18.0.1:23947", cwd=root)
        running_server = service()
        eventually(lambda: run(ara, "rooms", "--access", access, cwd=root, env=observer).returncode == 0)
        assert not rooms(), "the service must start with an empty room list"
        foreign = root / "foreign"
        foreign.mkdir()
        foreign_state = foreign / "state.json"
        check(server, "--state", foreign_state, "gen-access", "--server", "198.18.0.1:23947", cwd=root)
        mismatched = json.loads(access.read_text())
        mismatched["cert_pem"] = (foreign / "server.crt").read_text()
        wrong_cert = root / "wrong-cert.json"
        wrong_cert.write_text(json.dumps(mismatched))
        refused = run(ara, "rooms", "--access", wrong_cert, cwd=root, env=observer)
        assert refused.returncode and "invalid peer certificate" in refused.stderr + refused.stdout, refused
        wrong_access = root / "wrong-access.json"
        file = json.loads(access.read_text())
        wrong_access.write_text(json.dumps(dict(file, token="invalid-test-token")))
        denied = run(ara, "rooms", "--access", wrong_access, cwd=root, env=observer)
        assert denied.returncode and "invalid access token" in denied.stderr + denied.stdout, denied
        grace_creator = launch(1, "--create")
        original_address = eventually(lambda: vip(1))
        grace_room = eventually(rooms).split()[0]
        stop(grace_creator)
        eventually(lambda: grace_room not in rooms())
        returning = launch(1, "--room", grace_room)
        assert eventually(lambda: vip(1)) == original_address
        eventually(lambda: grace_room in rooms())
        stop(returning)
        eventually(lambda: grace_room not in rooms())
        print("PASS vacant rooms leave the lobby, and the old code and virtual IP still work during grace", flush=True)

        launch(1, "--create")
        addresses = {1: eventually(lambda: vip(1))}
        room = eventually(rooms).split()[0]
        denied = run(ara, "up", "--access", access, "--identity", root / "wrong-key",
                     "--room", room, "--password", "wrong", "--port", "0", "--tcp-port", "0",
                     cwd=root, env=observer)
        assert denied.returncode and "wrong room password" in denied.stderr + denied.stdout, denied
        for i in range(2, 5):
            launch(i, "--room", room)
            addresses[i] = eventually(lambda: vip(i))
        assert len(set(addresses.values())) == 4
        eventually(lambda: "4/8" in rooms())
        every_route(range(1, 5))
        print("PASS four real TUN nodes, 12 directed ICMP routes, and WSS certificate/token/password rejection", flush=True)

        payload = root / "payload.bin"
        payload.write_bytes(os.urandom(1_000_003))
        receiver = start(
            *in_node(4, ara, "recv", "--dir", root / "received", "--auto-accept"),
            log="receive.txt",
            env=dict(os.environ, HOME=str(root / "receive-profile")),
        )
        eventually(lambda: "43001" in check(*in_node(4, "ss", "-ltn")))
        check(*in_node(1, ara, "send", "--to", addresses[4], "--file", payload))
        assert (root / "received" / payload.name).read_bytes() == payload.read_bytes()
        stop(receiver)
        print("PASS 1,000,003 bytes preserved by CLI through real TUN devices", flush=True)

        stop(running_server)
        running_server = service()
        eventually(lambda: (result := run(ara, "rooms", "--access", access, cwd=root,
                                           env=observer)).returncode == 0
                   and "4/8" in result.stdout)
        assert all(vip(i) == addresses[i] for i in addresses)
        every_route(range(1, 5))
        print("PASS WSS service restart, membership restored and VIPs retained", flush=True)

        for i in addresses:
            check("bridge", "link", "set", "dev", f"v{i}", "isolated", "on")
        assert not ping(1, "198.18.0.14"), "direct underlay path must be unavailable"
        eventually(lambda: ping(1, addresses[4]))
        eventually(lambda: ping(4, addresses[1]))
        print("PASS bidirectional VPN delivery with all direct underlay paths isolated", flush=True)

        check(server, "--state", state, "kick", "--room", room, cwd=root)
        eventually(lambda: room not in rooms())
        assert not ping(1, addresses[4]), "kicked peers still exchanged packets"
        print("PASS room kick removes active membership and server-relayed reachability", flush=True)

        for process in reversed(processes):
            stop(process)
        for i in addresses:
            check("bridge", "link", "set", "dev", f"v{i}", "isolated", "off")
        keys = [
            check(ara, "id", env=dict(os.environ, HOME=str(root / f"offline{i}")))
            for i in (1, 2)
        ]
        offline(1, "198.18.0.12:23947", keys[1], "10.99.0.102", "10.99.0.101")
        assert eventually(lambda: vip(1)) == "10.99.0.101"
        def local_udp_port():
            output = (root / "offline1.txt").read_text()
            marker = "Offline UDP listening on local port "
            if marker in output:
                return int(output.split(marker, 1)[1].split(";", 1)[0])
            return None

        port = eventually(local_udp_port)
        offline(2, f"198.18.0.11:{port}", keys[0], "10.99.0.101", "10.99.0.102")
        assert eventually(lambda: vip(2)) == "10.99.0.102"
        eventually(lambda: ping(2, "10.99.0.101"))
        eventually(lambda: ping(1, "10.99.0.102"))
        print("PASS offline peer-to-peer TUN using the client's reported UDP port", flush=True)
    except Exception:
        for log in sorted(root.glob("*.txt")):
            print(f"{log.name}:\n" + "\n".join(log.read_text().splitlines()[-12:]), file=sys.stderr)
        raise
    finally:
        for process in reversed(processes):
            stop(process)
        for ns in reversed(namespaces):
            check("ip", "netns", "delete", ns)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="ara-tun-test-") as directory:
        validate(*(Path(arg).resolve(strict=True) for arg in sys.argv[1:]), Path(directory))
