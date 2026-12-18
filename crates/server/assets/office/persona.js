// Who works in the office. The ids (E1-E5) stay fixed for the test hooks and the seat order;
// each colleague has a name, a translated role and bio (`persona_<id>_role` / `_bio` in the
// client strings), a fixed look and a few habits that bias what they do between tasks.

export const PERSONAS = [
  {
    id: "E1", name: "Maya Chen", first: "Maya",
    look: { skin: 0xf1c9a5, hair: 0x1a1412, shirt: 0x4b79c4, pants: 0x2c3140, style: "bob", glasses: true },
    likes: { coffee: 1, water: 1, read: 3, whiteboard: 2, print: 1 },
  },
  {
    id: "E2", name: "Daniel Okafor", first: "Daniel",
    look: { skin: 0x8d5a3b, hair: 0x111111, shirt: 0xd17a4b, pants: 0x3b3b3b, style: "short" },
    likes: { coffee: 3, water: 2, whiteboard: 3, sofa: 1, phone: 1 },
  },
  {
    id: "E3", name: "Sofia Martins", first: "Sofia",
    look: { skin: 0xe0b48f, hair: 0x6b4a2b, shirt: 0x4bc48a, pants: 0x23324a, style: "long" },
    likes: { coffee: 2, print: 3, water: 1, read: 1, phone: 1 },
  },
  {
    id: "E4", name: "Kenji Watanabe", first: "Kenji",
    look: { skin: 0xe8bf9a, hair: 0x2b1d14, shirt: 0x3a3f4b, pants: 0x4a3f35, style: "short", glasses: true },
    likes: { studio: 4, coffee: 2, sofa: 1, fridge: 1 },
  },
  {
    id: "E5", name: "Priya Nair", first: "Priya",
    look: { skin: 0xa8714d, hair: 0x111111, shirt: 0x9a6ad1, pants: 0x2c3140, style: "bun", headset: true },
    likes: { coffee: 1, water: 3, phone: 2, sofa: 2, fridge: 1 },
  },
];
