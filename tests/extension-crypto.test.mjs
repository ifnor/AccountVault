import test from "node:test";
import assert from "node:assert/strict";
import {
  decryptVaultEnvelope,
  decryptVaultEnvelopeWithKey,
  encryptVaultEnvelope,
  generateTotp,
  smartMergeRecords
} from "../browser-extension/crypto_vault.js";

test("encryptVaultEnvelope + decryptVaultEnvelopeWithKey round-trip", async () => {
  const keyHex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
  const saltHex = "aabbccddeeff00112233445566778899";
  const sampleRecords = [
    {
      id: "rec-1",
      title: "GitHub",
      username: "octocat",
      email: "octocat@example.com",
      password: "s3cr3t-password!",
      updated_at: 1700000000,
      deleted_at: null
    }
  ];

  const blob = await encryptVaultEnvelope(sampleRecords, keyHex, saltHex);
  const parsed = JSON.parse(blob);
  assert.equal(parsed.version, 1);
  assert.equal(parsed.salt, saltHex);
  assert.equal(parsed.nonce.length, 24); // 12 bytes hex

  const decrypted = await decryptVaultEnvelopeWithKey(blob, keyHex, saltHex);
  assert.deepEqual(decrypted.records, sampleRecords);
  assert.equal(decrypted.keyHex, keyHex);
  assert.equal(decrypted.saltHex, saltHex);
});

test("decryptVaultEnvelopeWithKey rejects mismatched salt or wrong key", async () => {
  const keyHex = "1111111111111111111111111111111111111111111111111111111111111111";
  const wrongKeyHex = "2222222222222222222222222222222222222222222222222222222222222222";
  const saltHex = "00112233445566778899aabbccddeeff";
  const otherSaltHex = "ffeeddccbbaa99887766554433221100";

  const blob = await encryptVaultEnvelope([{ id: "1", title: "Demo" }], keyHex, saltHex);

  await assert.rejects(
    () => decryptVaultEnvelopeWithKey(blob, keyHex, otherSaltHex),
    /盐值已变更/
  );
  await assert.rejects(
    () => decryptVaultEnvelopeWithKey(blob, wrongKeyHex, saltHex),
    /缓存密钥解密失败/
  );
});

test("decryptVaultEnvelope rejects malformed envelope and wrong master password", async () => {
  await assert.rejects(
    () => decryptVaultEnvelope(JSON.stringify({ version: 1 }), "password"),
    /云端保险库格式无效/
  );

  const keyHex = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  const saltHex = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  const blob = await encryptVaultEnvelope([{ id: "1", title: "Demo" }], keyHex, saltHex);

  await assert.rejects(
    () => decryptVaultEnvelope(blob, "definitely-wrong-password"),
    /主密码错误/
  );
});

test("generateTotp matches RFC 4226 HOTP test vectors and produces valid 6-digit TOTP", async () => {
  // RFC 4226 secret "12345678901234567890" -> Base32 "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
  const rfcSecret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
  const c0 = await generateTotp(`otpauth://hotp/RFC?secret=${rfcSecret}&counter=0`);
  const c1 = await generateTotp(`otpauth://hotp/RFC?secret=${rfcSecret}&counter=1`);
  const c2 = await generateTotp(`otpauth://hotp/RFC?secret=${rfcSecret}&counter=2`);

  assert.equal(c0.code, "755224");
  assert.equal(c0.remaining, 0);
  assert.equal(c1.code, "287082");
  assert.equal(c2.code, "359152");

  const totp = await generateTotp(rfcSecret);
  assert.match(totp.code, /^\d{6}$/);
  assert.ok(totp.remaining >= 1 && totp.remaining <= 30);

  const empty = await generateTotp("");
  assert.equal(empty.code, "");
  assert.equal(empty.remaining, 0);
});

test("smartMergeRecords merges additively, picks newer updated_at, and respects tombstones", () => {
  const local = [
    { id: "a", title: "Old A", updated_at: 100, deleted_at: null },
    { id: "b", title: "Newer Local B", updated_at: 300, deleted_at: null },
    { id: "c", title: "Local Only C", updated_at: 150, deleted_at: null },
    { id: "d", title: "Alive Local D", updated_at: 200, deleted_at: null }
  ];
  const remote = [
    { id: "a", title: "Newer Remote A", updated_at: 250, deleted_at: null },
    { id: "b", title: "Stale Remote B", updated_at: 200, deleted_at: null },
    { id: "d", title: "Deleted Remote D", updated_at: 200, deleted_at: 350 },
    { id: "e", title: "Remote Only E", updated_at: 180, deleted_at: null }
  ];

  const merged = smartMergeRecords(local, remote);
  const byId = Object.fromEntries(merged.map((r) => [r.id, r]));

  assert.equal(merged.length, 5);
  assert.equal(byId.a.title, "Newer Remote A");
  assert.equal(byId.b.title, "Newer Local B");
  assert.equal(byId.c.title, "Local Only C");
  assert.equal(byId.d.deleted_at, 350);
  assert.equal(byId.e.title, "Remote Only E");
});
