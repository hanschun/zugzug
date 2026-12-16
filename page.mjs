/** The page: a top-down skirmish map played by mouse, keys or one finger, on the simple tier. */
export default {
  name: 'zugzug',
  package: 'zugzug',
  title: 'ZugZug',
  tier: 'simple',
  html: 'web/index.html',
  // The seed a page's world starts from: `SEED` in src/lib.rs, which the build holds this to.
  seed: 1,
  shaders: 'shapes and text in fixture.wasm; the atlas is one white texel',
  start: options => ({ paused: !!options.paused, seat: options.seat ?? 0, online: !!options.online, ai: options.online ? 0 : (options.ai ?? 2) }),
  keys: {
    ArrowLeft: 'pan_left', KeyA: 'pan_left', ArrowRight: 'pan_right', KeyD: 'pan_right',
    ArrowUp: 'pan_up', KeyW: 'pan_up', ArrowDown: 'pan_down', KeyS: 'pan_down',
    KeyM: 'move', KeyG: 'harvest', KeyR: 'return', KeyX: 'stop', KeyQ: 'attack',
    Digit1: 'slot1', Digit2: 'slot2', Digit3: 'slot3', Digit4: 'slot4', Digit5: 'slot5', Digit6: 'slot6', Escape: 'cancel',
  },
  // Names a delivery still holds until the engine's owners of them change. Each list only falls.
  namesHeld: {
    nightly: ['Args', 'Entity', 'Pose', 'Quat', 'Shape', 'Sprite', 'Text', 'Vec3'],
    stable: ['Args', 'Control', 'Controls', 'Empty', 'Entity', 'None', 'Players', 'Pose', 'Quat', 'Shape', 'Sprite', 'Terrain', 'Text', 'Vec3', 'WorldPose'],
  },
};
