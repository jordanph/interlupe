#!/usr/bin/env python3
"""Bounded two-Pi decoder recovery check; existing releases, no sudo or HDMI."""
import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import select
import shlex
import subprocess
import time

# Persistent unprivileged controllers own only the children they start and stop
# them on stdin EOF, including when the Mac-side test raises an exception.
PROBE = r'''
import hashlib, json, pathlib, subprocess, sys
config = json.loads(sys.argv[1])
root = pathlib.Path.home() / 'video-sync'
binary = (root / 'current/video-sync').resolve(strict=True)
out = root / 'artifacts' / config['run']
out.mkdir(parents=True, exist_ok=True)
role = config['role']
log = (out / (role + '.log')).open('a')
observations = out / (role + '.jsonl')
if role == 'coordinator':
    command = [str(binary), 'coordinator', '--listen', '0.0.0.0:19400', '--duration', '0']
else:
    command = [str(binary), 'player', '--continuous', '--node', role, '--startup-timeout', '15',
        '--coordinator', config['address'], '--backend', config.get('backend', 'gstreamer'), '--decoder', config['decoder'],
        '--media', str(root / config['media']), '--output', str(observations)]
process = None

def stop():
    if process is not None and process.poll() is None:
        process.terminate()
        try: process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()

def emit(value):
    print(json.dumps(value), flush=True)
try:
    emit(dict(event='controller', binary=str(binary), sha256=hashlib.sha256(binary.read_bytes()).hexdigest()))
    for line in sys.stdin:
        action = json.loads(line)['action']
        if action in ('start', 'restart', 'stop'):
            stop()
        if action in ('start', 'restart'):
            process = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        records = []
        if observations.exists():
            for record in observations.read_text().splitlines():
                try: records.append(json.loads(record))
                except json.JSONDecodeError: pass
        emit(dict(pid=process.pid if process else None,
            returncode=process.poll() if process else None, records=records))
finally:
    stop()
    log.close()
'''


class Controller:
    def __init__(self, host, config, output):
        self.error_log = (output / (config['role'] + '-ssh.log')).open('w')
        self.process = subprocess.Popen(['ssh', '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=8', host,
            'python3 -u -c ' + shlex.quote(PROBE) + ' ' + shlex.quote(json.dumps(config))],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.error_log, text=True)
        try:
            self.metadata = self.read()
        except BaseException:
            self.close()
            raise

    def read(self):
        if not select.select([self.process.stdout], [], [], 15)[0]:
            raise TimeoutError('remote controller response timed out')
        line = self.process.stdout.readline()
        if not line:
            raise RuntimeError('remote controller exited; see SSH logs')
        return json.loads(line)

    def call(self, action='status'):
        self.process.stdin.write(json.dumps(dict(action=action)) + '\n')
        self.process.stdin.flush()
        return self.read()

    def close(self):
        self.process.stdin.close()
        try:
            self.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.error_log.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--host-a', required=True)
    parser.add_argument('--host-b', required=True)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--display-b', action='store_true', help='Use KMS HDMI on Pi 5; requires a connected display')
    args = parser.parse_args()
    for host in (args.host_a, args.host_b):
        if not re.fullmatch(r'[a-zA-Z0-9_@.:-]+', host) or host.startswith('-'):
            parser.error('invalid SSH destination')
    run = 'recovery-' + datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%SZ')
    output = args.output or Path('artifacts/pi-runs') / run
    output.mkdir(parents=True, exist_ok=False)
    # Reuse the pair test's no-running-players and clock preflight.
    from pi_pair import preflight
    metadata = {node: preflight(host) for node, host in [('a', args.host_a), ('b', args.host_b)]}
    address = metadata['a']['ipv4'] + ':19400'
    controllers = {}
    report = dict(run=run, backend_b='kms' if args.display_b else 'gstreamer',
                  scope='recovery only; not physical display synchronization', preflight=metadata, stages={})
    try:
        for role, host, extra in [
            ('coordinator', args.host_a, {}),
            ('player-a', args.host_a, dict(decoder='v4l2h264dec', media='media/player-a.mp4')),
            ('player-b', args.host_b, dict(decoder='v4l2slh265dec', media='media/player-a-hevc.mp4',
                                         backend='kms' if args.display_b else 'gstreamer'))]:
            controllers[role] = Controller(host, dict(run=run, role=role, address=address, **extra), output)
            controllers[role].call('start')
        report['controllers'] = {key: value.metadata for key, value in controllers.items()}

        def wait(stage, predicate):
            deadline = time.monotonic() + 40
            while time.monotonic() < deadline:
                status = {role: controller.call() for role, controller in controllers.items()}
                if any(value['returncode'] is not None for value in status.values()):
                    raise RuntimeError('a playback process exited')
                if predicate(status):
                    report['stages'][stage] = status
                    print(stage + ': passed', flush=True)
                    return status
                time.sleep(.5)
            raise TimeoutError(stage)

        def health(status, node):
            return [r for r in status[node]['records'] if r['event'] == 'health']
        initial = wait('initial_playback', lambda s: all(health(s, n) for n in ('player-a', 'player-b')))
        session_id = health(initial, 'player-a')[-1]['session_id']
        time.sleep(4)
        controllers['player-b'].call('restart')
        joined = wait('player_restart', lambda s: len(health(s, 'player-b')) >= 2)
        last = health(joined, 'player-b')[-1]
        assert last['session_id'] == session_id and last['absolute_frame'] >= 90, last
        assert last['dropped'] == 0, last
        controllers['coordinator'].call('stop')
        time.sleep(2)
        assert all(controllers[n].call()['returncode'] is None for n in ('player-a', 'player-b'))
        controllers['coordinator'].call('start')
        recovered = wait('coordinator_restart', lambda s: all(
            health(s, n) and health(s, n)[-1]['session_id'] != session_id for n in ('player-a', 'player-b')))
        new_id = health(recovered, 'player-a')[-1]['session_id']
        assert health(recovered, 'player-b')[-1]['session_id'] == new_id
        wait('continued_looping', lambda s: all(
            len([r for r in health(s, n) if r['session_id'] == new_id]) >= 2
            for n in ('player-a', 'player-b')))
        report['passed'] = True
    except Exception as error:
        report['passed'] = False
        report['error'] = str(error)
        raise
    finally:
        for controller in controllers.values():
            try:
                controller.close()
            except Exception as error:
                report['cleanup_error'] = str(error)
                report['passed'] = False
        for node, host in [('a', args.host_a), ('b', args.host_b)]:
            subprocess.run(['rsync', '-az', f'{host}:video-sync/artifacts/{run}/', str(output / node) + '/'], check=False)
        (output / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
        print('Evidence: ' + str(output), flush=True)


if __name__ == '__main__':
    main()
