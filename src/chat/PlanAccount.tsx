import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { SUBSCRIPTION_SETUP, accountText, planAccount, presetOf, type AccountStatus } from "../ai/brain";

/**
 * Sign-in for a monthly-plan brain: who is signed in, and buttons to sign
 * in, switch account or sign out. The CLI does the sign-in in the browser.
 */
export function PlanAccount({ provider }: { provider: string }) {
  const name = presetOf(provider).label;
  const [acct, setAcct] = useState<AccountStatus | null>(null);
  const [busy, setBusy] = useState<"login" | "logout" | null>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [confirmOut, setConfirmOut] = useState(false);
  const [msg, setMsg] = useState<string | null>(null);

  useEffect(() => {
    setAcct(null);
    setMsg(null);
    setConfirmOut(false);
    planAccount.status(provider).then(setAcct).catch((e) => setMsg(String(e)));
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
    setConfirmOut(false);
    setBusy("login");
    try {
      if (switching) await planAccount.logout(provider);
      const a = await planAccount.login(provider);
      setAcct(a);
      setMsg(a.logged_in ? "Login ສຳເລັດ ✓" : "ຍັງບໍ່ໄດ້ login: ລອງໃໝ່ອີກເທື່ອ");
    } catch (e) {
      setMsg(String(e));
      planAccount.status(provider).then(setAcct).catch(() => {});
    } finally {
      setBusy(null);
      setUrl(null);
    }
  }

  async function logout() {
    setConfirmOut(false);
    setBusy("logout");
    try {
      setAcct(await planAccount.logout(provider));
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
          {busy === "login" ? "ລໍ login ໃນ browser… (ເລືອກບັນຊີທີ່ຈ່າຍແພັກເກັດ)" : acct ? accountText(acct, name) : "ກຳລັງກວດ…"}
        </span>
      </div>

      {acct && !acct.installed && <span className="muted url-hint">{SUBSCRIPTION_SETUP[provider]}</span>}

      {busy === "login" && url && (
        <span className="muted url-hint">
          browser ບໍ່ເປີດເອງບໍ?{" "}
          <button type="button" className="link" onClick={() => openUrl(url).catch(() => {})}>
            ເປີດໜ້າ login
          </button>
        </span>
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
