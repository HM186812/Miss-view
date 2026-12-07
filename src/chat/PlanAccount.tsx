import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { SUBSCRIPTION_SETUP, accountText, planAccount, presetOf, type AccountStatus, type GoogleAccount } from "../ai/brain";

/**
 * Sign-in for a monthly-plan brain: who is signed in, and buttons to sign
 * in, switch account or sign out. For Antigravity (Google), also lists saved
 * and existing Google accounts for 1-click switching and adding more accounts.
 */
export function PlanAccount({ provider }: { provider: string }) {
  const name = presetOf(provider).label;
  const isGoogle = provider === "antigravity";
  const [acct, setAcct] = useState<AccountStatus | null>(null);
  const [googleList, setGoogleList] = useState<GoogleAccount[]>([]);
  const [busy, setBusy] = useState<"login" | "logout" | "switch" | null>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [authCode, setAuthCode] = useState("");
  const [confirmOut, setConfirmOut] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);

  async function refreshGoogleList() {
    if (!isGoogle) return;
    try {
      setGoogleList(await planAccount.listGoogle());
    } catch {
      // Ignore if CLI not installed yet.
    }
  }

  useEffect(() => {
    setAcct(null);
    setGoogleList([]);
    setMsg(null);
    setConfirmOut(false);
    planAccount.status(provider).then(setAcct).catch((e) => setMsg(String(e)));
    if (provider === "antigravity") {
      planAccount.listGoogle().then(setGoogleList).catch(() => {});
    }
  }, [provider]);

  useEffect(() => {
    const off = listen<string>("plan-login-url", ({ payload }) => setUrl(payload));
    return () => {
      off.then((f) => f());
    };
  }, []);

  async function login(switching: boolean) {
    setMsg(null);
    setUrl(null);
    setAuthCode("");
    setConfirmOut(false);
    setBusy("login");
    try {
      if (switching && !isGoogle) await planAccount.logout(provider);
      const a = isGoogle ? await planAccount.addGoogle() : await planAccount.login(provider);
      setAcct(a);
      await refreshGoogleList();
      setMsg(a.logged_in ? "Login ສຳເລັດ ✓" : "ຍັງບໍ່ໄດ້ login: ລອງໃໝ່ອີກເທື່ອ");
    } catch (e) {
      setMsg(String(e));
      planAccount.status(provider).then(setAcct).catch(() => {});
      await refreshGoogleList();
    } finally {
      setBusy(null);
      setUrl(null);
      setAuthCode("");
    }
  }

  async function sendAuthCode() {
    const c = authCode.trim();
    if (!c) return;
    try {
      await planAccount.submitCode(c);
      setAuthCode("");
      setMsg("ສົ່ງລະຫັດແລ້ວ, ກຳລັງຢືນຢັນ…");
    } catch (e) {
      setMsg(String(e));
    }
  }

  async function pickGoogle(item: GoogleAccount) {
    if (item.active || busy) return;
    setMsg(null);
    setUrl(null);
    setConfirmOut(false);
    setBusy(item.saved ? "switch" : "login");
    try {
      const a = await planAccount.switchGoogle(item.email);
      setAcct(a);
      await refreshGoogleList();
      setMsg(a.logged_in ? `ສະຫຼັບໄປໃຊ້ ${a.email ?? item.email} ແລ້ວ ✓` : "ຍັງບໍ່ໄດ້ login: ລອງໃໝ່ອີກເທື່ອ");
    } catch (e) {
      setMsg(String(e));
      planAccount.status(provider).then(setAcct).catch(() => {});
      await refreshGoogleList();
    } finally {
      setBusy(null);
      setUrl(null);
    }
  }

  async function removeGoogle(email: string) {
    if (busy) return;
    setMsg(null);
    setBusy("logout");
    try {
      setAcct(await planAccount.removeGoogle(email));
      await refreshGoogleList();
      setMsg(`ລຶບບັນຊີ ${email} ອອກແລ້ວ`);
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy(null);
    }
  }

  async function logout() {
    setConfirmOut(false);
    setBusy("logout");
    try {
      setAcct(await planAccount.logout(provider));
      await refreshGoogleList();
      setMsg("ອອກຈາກລະບົບແລ້ວ");
    } catch (e) {
      setMsg(String(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="plan-account" role="group" aria-label={`ບັນຊີ ${name}`}>
      <div className="plan-account-head">
        <span className="plan-account-label">ບັນຊີ</span>
        <span className={acct?.logged_in ? "plan-account-who" : "plan-account-who muted"}>
          {busy === "login"
            ? "ລໍ login ໃນ browser… (ເລືອກບັນຊີ Google ທີ່ຕ້ອງການ)"
            : busy === "switch"
              ? "ກຳລັງສະຫຼັບບັນຊີ…"
              : acct
                ? accountText(acct, name)
                : "ກຳລັງກວດ…"}
        </span>
      </div>

      {acct && !acct.installed && <span className="muted url-hint">{SUBSCRIPTION_SETUP[provider]}</span>}

      {isGoogle && acct?.installed && googleList.length > 0 && (
        <div className="google-acct-list" role="radiogroup" aria-label="ເລືອກບັນຊີ Google">
          {googleList.map((item) => (
            <div key={item.email} className={`google-acct-row${item.active ? " active" : ""}`}>
              <button
                type="button"
                role="radio"
                aria-checked={item.active}
                className="google-acct-pick"
                disabled={!!busy || item.active}
                onClick={() => pickGoogle(item)}
                title={item.active ? "ກຳລັງໃຊ້ບັນຊີນີ້" : item.saved ? "ກົດເພື່ອສະຫຼັບທັນທີ" : "ກົດເພື່ອ login ບັນຊີນີ້"}
              >
                <span className={`google-acct-dot${item.active ? " on" : ""}`} aria-hidden />
                <span className="google-acct-email">{item.email}</span>
                <span className="google-acct-badge">
                  {item.active ? "ກຳລັງໃຊ້" : item.saved ? "ພ້ອມສະຫຼັບ" : "ຕ້ອງ login"}
                </span>
              </button>
              {item.saved && (
                <button
                  type="button"
                  className="google-acct-del"
                  disabled={!!busy}
                  onClick={() => removeGoogle(item.email)}
                  aria-label={`ລຶບ ${item.email}`}
                  title="ລຶບບັນຊີນີ້ອອກຈາກລາຍຊື່"
                >
                  ×
                </button>
              )}
            </div>
          ))}
        </div>
      )}

      {busy === "login" && url && (
        <>
          <span className="muted url-hint">
            browser ບໍ່ເປີດເອງບໍ?{" "}
            <button type="button" className="link" onClick={() => openUrl(url).catch(() => {})}>
              ເປີດໜ້າ login
            </button>
          </span>
          {isGoogle && (
            <div className="google-code-row">
              <input
                type="text"
                value={authCode}
                onChange={(e) => setAuthCode(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    sendAuthCode();
                  }
                }}
                placeholder="ຖ້າໜ້າເວັບໃຫ້ລະຫັດ (code), ວາງໃສ່ນີ້…"
                spellCheck={false}
                aria-label="ລະຫັດຢືນຢັນ Google OAuth"
              />
              <button type="button" className="secondary" disabled={!authCode.trim()} onClick={sendAuthCode}>
                ຢືນຢັນ
              </button>
            </div>
          )}
        </>
      )}

      {acct?.installed && (
        <div className="row plan-account-actions">
          {busy === "login" ? (
            <button type="button" className="text-btn" onClick={() => planAccount.cancel()}>
              ຍົກເລີກ
            </button>
          ) : confirmOut ? (
            <>
              <span className="muted">ອອກຈາກລະບົບ {name} ແທ້ບໍ?</span>
              <button type="button" className="secondary" onClick={logout}>
                ອອກ
              </button>
              <button type="button" className="text-btn" onClick={() => setConfirmOut(false)}>
                ບໍ່
              </button>
            </>
          ) : isGoogle ? (
            <>
              <button type="button" className="secondary" disabled={!!busy} onClick={() => login(true)}>
                + ເພີ່ມບັນຊີ Google
              </button>
              {acct.logged_in && (
                <button type="button" className="text-btn" disabled={!!busy} onClick={() => setConfirmOut(true)}>
                  ອອກຈາກລະບົບ
                </button>
              )}
            </>
          ) : acct.logged_in ? (
            <>
              <button type="button" className="secondary" disabled={!!busy} onClick={() => login(true)}>
                ປ່ຽນບັນຊີ
              </button>
              <button type="button" className="text-btn" disabled={!!busy} onClick={() => setConfirmOut(true)}>
                ອອກຈາກລະບົບ
              </button>
            </>
          ) : (
            <button type="button" className="secondary" disabled={!!busy} onClick={() => login(false)}>
              Login
            </button>
          )}
        </div>
      )}

      {msg && (
        <span className="muted url-hint" role="status">
          {msg}
        </span>
      )}
    </div>
  );
}
