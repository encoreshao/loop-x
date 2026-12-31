// The office's computers and phones, drawn in code at their real sizes: every style of office
// furnishes its desks from here. Each builder adds to a parent group at (x, y, z), `y` being the
// surface it stands on; screens and lids face +z. Metres.

const mixed = (THREE, w, h, draw) => {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  draw(c.getContext("2d"), w, h);
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  t.anisotropy = 8;
  return t;
};

/// Five rows of keys as `[x, width]` in key units, 14.5 across, staggered as on a real keyboard.
const ROWS = [
  Array.from({ length: 14 }, (_, i) => [i, i === 13 ? 1.5 : 1]),
  [[0, 1.5], ...Array.from({ length: 13 }, (_, i) => [1.5 + i, 1])],
  [[0, 1.8], ...Array.from({ length: 11 }, (_, i) => [1.8 + i, 1]), [12.8, 1.7]],
  [[0, 2.3], ...Array.from({ length: 10 }, (_, i) => [2.3 + i, 1]), [12.3, 2.2]],
  [[0, 1], [1, 1], [2, 1], [3, 1.25], [4.25, 5], [9.25, 1.25], [10.5, 1], [11.5, 1], [12.5, 1], [13.5, 1]],
];
const UNITS = 14.5;

/// `createEquipment(THREE, kit)`: the builders, sharing one set of materials.
export function createEquipment(THREE, kit) {
  const { M, box, cyl, ball, shape, tube, plane, add } = kit;
  const alu = M(0xc9ccd1, { roughness: 0.32, metalness: 0.75, envMapIntensity: 0.9 });
  const dark = M(0x2a2d32, { roughness: 0.45, metalness: 0.4 });
  const black = M(0x111316, { roughness: 0.28 }), rubber = M(0x1c1e22, { roughness: 0.85 });
  const white = M(0xf3f3f1, { roughness: 0.4 }), key = M(0xfbfbfa, { roughness: 0.55 });
  const led = M(0xffffff, { emissive: 0xffffff, emissiveIntensity: 0.8 });
  let deck = null, editor = null, home = null;

  /// The laptop's black keys, with their legends.
  const deckKeys = () =>
    (deck ||= M(0xffffff, {
      roughness: 0.6,
      map: mixed(THREE, 580, 220, (x, w, h) => {
        x.fillStyle = "#b9bcc2";
        x.fillRect(0, 0, w, h);
        const u = w / UNITS, rh = h / ROWS.length;
        x.textAlign = "center";
        x.font = `${rh * 0.34}px sans-serif`;
        const letters = ["`1234567890-=", " QWERTYUIOP[]\\", " ASDFGHJKL;' ", " ZXCVBNM,./ ", ""];
        ROWS.forEach((row, r) =>
          row.forEach(([k, n], i) => {
            x.fillStyle = "#17181b";
            x.beginPath();
            x.roundRect(k * u + 2, r * rh + 2, n * u - 4, rh - 4, 5);
            x.fill();
            x.fillStyle = "#d9dbe0";
            x.fillText(letters[r][i] || "", (k + n / 2) * u, (r + 0.62) * rh);
          }),
        );
      }),
    }));
  /// A code editor, as the laptops show it.
  const editorScreen = () => {
    if (editor) return editor;
    const map = mixed(THREE, 640, 400, (x, w, h) => {
      x.fillStyle = "#1e2230";
      x.fillRect(0, 0, w, h);
      x.fillStyle = "#171a25";
      x.fillRect(0, 0, 130, h);
      x.fillStyle = "#2a2f41";
      x.fillRect(0, 0, w, 26);
      ["#ff5f57", "#febc2e", "#28c840"].forEach((c, i) => {
        x.fillStyle = c;
        x.beginPath();
        x.arc(16 + i * 16, 13, 5, 0, 7);
        x.fill();
      });
      for (let i = 0; i < 13; i++) {
        x.fillStyle = i === 4 ? "#dfe4f5" : "#626a85";
        x.fillRect(18 + (i % 3 ? 12 : 0), 44 + i * 26, 40 + ((i * 37) % 50), 7);
      }
      const colours = ["#c792ea", "#82aaff", "#c3e88d", "#f78c6c", "#a6accd"];
      for (let i = 0; i < 17; i++) {
        let at = 152 + [0, 18, 36, 36, 18][i % 5];
        for (let k = 0; k < 2 + ((i * 7) % 4); k++) {
          const n = 28 + ((i * 53 + k * 31) % 76);
          x.fillStyle = colours[(i + k * 2) % 5];
          if (i % 6 !== 5) x.fillRect(at, 42 + i * 21, n, 8);
          at += n + 10;
        }
      }
    });
    return (editor = M(0x000000, { emissive: 0xffffff, emissiveMap: map, map, emissiveIntensity: 0.95, roughness: 0.25 }));
  };
  /// A phone's home screen.
  const homeScreen = () => {
    if (home) return home;
    const map = mixed(THREE, 128, 264, (x, w, h) => {
      const g = x.createLinearGradient(0, 0, w, h);
      g.addColorStop(0, "#3a6fd8");
      g.addColorStop(1, "#c56bb0");
      x.fillStyle = g;
      x.fillRect(0, 0, w, h);
      const tints = ["#fff", "#5ad06b", "#ffb340", "#ff6961", "#5ac8fa", "#af8cff"];
      for (let i = 0; i < 20; i++) {
        x.fillStyle = tints[(i * 5) % 6];
        x.beginPath();
        x.roundRect(11 + (i % 4) * 28, 30 + Math.floor(i / 4) * 36 + (i > 15 ? 28 : 0), 22, 22, 6);
        x.fill();
      }
    });
    return (home = M(0x000000, { emissive: 0xffffff, emissiveMap: map, map, emissiveIntensity: 0.7, roughness: 0.2 }));
  };
  /// A plane lying face up on a surface, its top away from the viewer.
  const decal = (w, d, mat, x, y, z, g) => {
    const p = plane(w, d, mat, x, y, z, 0, g);
    p.rotation.x = -Math.PI / 2;
    return p;
  };

  return {
    /// A cable through `points`.
    cable: (g, points, r = 0.0035) => tube(points, r, rubber, g),

    /// A flat display `w` x `h` centred at height `y` over a desk at `desk`, on an aluminium stand;
    /// `picture` is what it shows, 9.5 mm in front of the group's origin.
    monitor(parent, { x, y, z, w, h, turn, desk }, picture) {
      const g = kit.group(x, y, z, turn, parent);
      // Black glass to the edge in a thin metal shell, its electronics in a shallow hump behind.
      box(w + 0.018, h + 0.018, 0.008, black, 0, 0, 0.0045, g, 0.003);
      box(w + 0.024, h + 0.024, 0.014, alu, 0, 0, -0.006, g, 0.007);
      box(w * 0.62, h * 0.6, 0.026, alu, 0, -0.01, -0.024, g, 0.012);
      plane(w, h, picture, 0, 0, 0.0095, 0, g).receiveShadow = false;
      // The webcam's bead and the power light.
      box(0.05, 0.016, 0.02, black, 0, h / 2 + 0.015, -0.002, g, 0.007);
      ball(0.0035, led, w / 2 - 0.02, -h / 2 - 0.0045, 0.0085, g);
      const foot = desk - y;
      box(0.07, -foot - 0.02, 0.012, alu, 0, foot / 2, -0.052, g, 0.005);
      box(0.1, 0.1, 0.022, alu, 0, 0, -0.045, g, 0.008);
      box(0.22, 0.008, 0.19, alu, 0, foot + 0.005, -0.02, g, 0.0035);
      // Its lead runs down the back of the stand.
      tube([[0.02, -0.08, -0.04], [0.02, foot * 0.6, -0.066], [0.02, foot + 0.02, -0.07], [0.05, foot + 0.006, -0.13]], 0.0035, rubber, g);
      return g;
    },

    keyboard(g, x, y, z) {
      const u = 0.0288;
      box(UNITS * u + 0.012, 0.009, 0.118, alu, x, y + 0.0055, z, g, 0.004);
      ROWS.forEach((row, r) => {
        for (const [k, n] of row) box(n * u - 0.0035, 0.006, 0.0185, key, x + (k + n / 2 - UNITS / 2) * u, y + 0.0128, z - 0.044 + r * 0.022, g, 0);
      });
    },

    mouse: (g, x, y, z) => {
      shape([[0, 0.027, 0.052], [0.01, 0.03, 0.055], [0.021, 0.023, 0.043], [0.028, 0.009, 0.02]], white, x, y, z, g, 18);
      box(0.004, 0.003, 0.02, dark, x, y + 0.026, z - 0.022, g, 0);
    },

    trackpad(g, x, y, z) {
      box(0.155, 0.007, 0.112, alu, x, y + 0.0035, z, g, 0.003);
      box(0.149, 0.0015, 0.106, white, x, y + 0.0075, z, g, 0);
    },

    /// An open laptop, `lean` radians past upright.
    laptop(parent, x, y, z, turn = 0, lean = 0.3) {
      const g = kit.group(x, y, z, turn, parent);
      box(0.312, 0.011, 0.22, alu, 0, 0.0075, 0, g, 0.005);
      for (const s of [-1, 1]) box(0.26, 0.002, 0.012, rubber, 0, 0.001, s * 0.09, g, 0);
      decal(0.272, 0.098, deckKeys(), 0, 0.0142, -0.036, g);
      box(0.12, 0.0008, 0.072, M(0xb3b7bd, { roughness: 0.4, metalness: 0.5 }), 0, 0.0136, 0.062, g, 0);
      cyl(0.005, 0.005, 0.24, dark, 0, 0.012, -0.108, g, 8).rotation.z = Math.PI / 2;
      const lid = kit.group(0, 0.013, -0.109, 0, g);
      lid.rotation.x = -lean;
      box(0.312, 0.212, 0.006, alu, 0, 0.107, -0.002, lid, 0.0028);
      box(0.304, 0.203, 0.002, black, 0, 0.107, 0.0015, lid, 0);
      plane(0.292, 0.183, editorScreen(), 0, 0.111, 0.0036, 0, lid).receiveShadow = false;
      return g;
    },

    /// A small desktop computer: a rounded aluminium block with its ports and power light.
    computer(g, x, y, z) {
      shape([[0, 0.058, 0.058], [0.004, 0.064, 0.064], [0.044, 0.064, 0.064], [0.049, 0.06, 0.06], [0.05, 0.045, 0.045]], alu, x, y + 0.003, z, g, 28, 5);
      cyl(0.05, 0.05, 0.004, rubber, x, y + 0.002, z, g, 20);
      for (const dx of [-0.035, -0.018]) box(0.01, 0.0045, 0.002, black, x + dx, y + 0.02, z + 0.064, g, 0);
      ball(0.002, led, x + 0.045, y + 0.02, z + 0.063, g);
    },

    /// The laptop's dock, its sockets towards the viewer.
    dock(g, x, y, z) {
      box(0.17, 0.026, 0.066, dark, x, y + 0.013, z, g, 0.007);
      for (const [dx, w] of [[-0.06, 0.013], [-0.035, 0.013], [-0.012, 0.008], [0.008, 0.008]]) box(w, 0.005, 0.002, black, x + dx, y + 0.014, z + 0.033, g, 0);
      ball(0.002, led, x + 0.065, y + 0.014, z + 0.033, g);
    },

    /// A phone lying face up.
    phone(parent, x, y, z, turn = 0) {
      const g = kit.group(x, y, z, turn, parent);
      box(0.072, 0.008, 0.147, dark, 0, 0.0045, 0, g, 0.0035);
      decal(0.066, 0.139, homeScreen(), 0, 0.0098, 0, g);
    },

    /// Over-ear headphones hung on a stand.
    headset(parent, x, y, z, turn = 0) {
      const g = kit.group(x, y, z, turn, parent);
      cyl(0.052, 0.056, 0.01, alu, 0, 0.005, 0, g);
      cyl(0.006, 0.006, 0.24, alu, 0, 0.125, 0, g, 10);
      box(0.05, 0.012, 0.03, alu, 0, 0.243, 0, g, 0.005);
      add(new THREE.TorusGeometry(0.078, 0.0075, 8, 20, Math.PI), rubber, 0, 0.176, 0, g);
      for (const s of [-1, 1]) {
        const cup = cyl(0.036, 0.034, 0.026, black, s * 0.077, 0.155, 0, g, 18), pad = cyl(0.034, 0.03, 0.014, rubber, s * 0.06, 0.155, 0, g, 18);
        cup.rotation.z = pad.rotation.z = Math.PI / 2;
      }
    },

    /// A desk telephone: a raked body with its display, twelve keys, handset and curled lead.
    telephone(parent, x, y, z, turn = 0) {
      const g = kit.group(x, y, z, turn, parent), top = kit.group(0, 0.032, 0, 0, g);
      top.rotation.x = 0.22;
      box(0.2, 0.026, 0.17, dark, 0, 0.012, 0, g, 0.008);
      box(0.2, 0.022, 0.18, black, 0, 0, 0, top, 0.008);
      box(0.1, 0.002, 0.045, M(0x9fc4b4, { emissive: 0x6f9c8a, emissiveIntensity: 0.35 }), 0.038, 0.012, -0.05, top, 0);
      for (let r = 0; r < 4; r++) for (let c = 0; c < 3; c++) box(0.02, 0.004, 0.013, key, 0.01 + c * 0.028, 0.012, -0.008 + r * 0.021, top, 0);
      box(0.044, 0.018, 0.19, black, -0.066, 0.03, 0, top, 0.008);
      for (const s of [-1, 1]) box(0.048, 0.024, 0.045, black, -0.066, 0.021, s * 0.075, top, 0.01);
      const curl = Array.from({ length: 25 }, (_, i) => [-0.085 - Math.sin(i / 24 * Math.PI) * 0.035 + Math.cos(i * 1.6) * 0.006, 0.012 + Math.sin(i * 1.6) * 0.006, 0.085 - i * 0.006]);
      tube(curl, 0.002, rubber, g);
    },
  };
}
