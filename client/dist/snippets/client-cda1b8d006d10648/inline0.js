
export function setStatus(label, restart, shoot, breaking, ended, winner) {
    document.querySelector('#game-status').textContent = label;
    document.querySelector('#restart').hidden = !restart;
    document.querySelector('#shoot').disabled = !shoot;
    globalThis.poolSetPullEnabled?.(shoot, breaking);
    globalThis.poolSetResult?.(label, ended, restart, winner);
}
export function readPlacementPointer() { return globalThis.poolPlacementPointer?.() ?? []; }
export function readFineAim() { return globalThis.poolFineAim?.() ?? 0; }
export function tipSide() { return Number(document.querySelector('#tip-side').value) / 100; }
export function tipTop() { return Number(document.querySelector('#tip-top').value) / 100; }
export function shotPower() { return globalThis.poolShotPower?.() ?? 0; }
export function setLocalScore(a, b, active, first, second, order) {
    globalThis.poolSetLocalScore?.(a, b, active, first, second, order);
}
export function shotRequested() {
    return globalThis.poolConsumeShot?.() ?? false;
}
export function embeddedActivity() {
    return window.parent !== window && new URLSearchParams(window.location.search).has('frame_id');
}
export function onlineEnabled() { return globalThis.poolOnline === true; }
export function sendAction(json) { globalThis.poolSend?.(json); }
export function takeState() { return globalThis.poolTakeState?.(); }
export function restartRequested() {
    const pending = globalThis.poolRestart === true;
    globalThis.poolRestart = false;
    return pending;
}
export function playSound(kind, volume) { globalThis.poolSound?.(kind, volume); }
export function shake() {
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
        document.querySelector('#pool').animate(
            [{ transform: 'translateX(0)' }, { transform: 'translateX(2px)' }, { transform: 'translateX(-2px)' }, { transform: 'translateX(0)' }],
            { duration: 130 }
        );
    }
}
