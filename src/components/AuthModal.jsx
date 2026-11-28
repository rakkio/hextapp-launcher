import React, { useState } from 'react';
import { Lock, LogIn, Mail, User, UserPlus, X } from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';

export default function AuthModal({ initialMode = 'login', onClose, onSuccess }) {
  const [mode, setMode] = useState(initialMode); // 'login' | 'register'
  const [name, setName] = useState('');
  const [username, setUsername] = useState('');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const handleSubmit = async (e) => {
    e.preventDefault();
    setError('');
    if (!email.trim() || !password) {
      setError('Completa tu correo/usuario y contraseña.');
      return;
    }
    if (mode === 'register' && password.length < 6) {
      setError('La contraseña debe tener al menos 6 caracteres.');
      return;
    }

    setBusy(true);
    try {
      const user =
        mode === 'login'
          ? await invokeCmd('auth_login', {
              identifier: email.trim(),
              password,
            })
          : await invokeCmd('auth_register', {
              name: name.trim() || username.trim() || email.split('@')[0],
              username: username.trim(),
              email: email.trim(),
              password,
            });
      onSuccess(user);
    } catch (err) {
      setError(typeof err === 'string' ? err : err?.message || 'Error de autenticación');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal auth-modal" onClick={(e) => e.stopPropagation()}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 14 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <img
              src="/logo.png"
              alt="Hextapp"
              style={{ width: 32, height: 32, borderRadius: 8, objectFit: 'contain' }}
            />
            <div>
              <h3 style={{ margin: 0, fontSize: 17 }}>Hextapp Account</h3>
              <span className="subtitle" style={{ fontSize: 11.5 }}>
                Conexión segura con api.hextapp.com
              </span>
            </div>
          </div>
          <button className="icon-circle" type="button" onClick={onClose}>
            <X size={15} />
          </button>
        </div>

        <div className="segmented-pills" style={{ width: '100%', marginBottom: 16 }}>
          <button
            type="button"
            className={`seg-pill ${mode === 'login' ? 'active' : ''}`}
            style={{ flex: 1 }}
            onClick={() => {
              setMode('login');
              setError('');
            }}
          >
            <LogIn size={13} style={{ marginRight: 5 }} /> Iniciar Sesión
          </button>
          <button
            type="button"
            className={`seg-pill ${mode === 'register' ? 'active' : ''}`}
            style={{ flex: 1 }}
            onClick={() => {
              setMode('register');
              setError('');
            }}
          >
            <UserPlus size={13} style={{ marginRight: 5 }} /> Registrarse
          </button>
        </div>

        <form onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {mode === 'register' && (
            <>
              <div className="auth-field">
                <User size={15} />
                <input
                  className="input"
                  placeholder="Nombre completo (opcional)"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </div>
              <div className="auth-field">
                <User size={15} />
                <input
                  className="input"
                  placeholder="Usuario (ej. player_one)"
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                />
              </div>
            </>
          )}

          <div className="auth-field">
            <Mail size={15} />
            <input
              className="input"
              type={mode === 'register' ? 'email' : 'text'}
              placeholder={mode === 'login' ? 'Correo o usuario' : 'Correo electrónico'}
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              required
            />
          </div>

          <div className="auth-field">
            <Lock size={15} />
            <input
              className="input"
              type="password"
              placeholder="Contraseña"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              required
            />
          </div>

          {error && (
            <div className="badge badge-warn" style={{ padding: '8px 10px', borderRadius: 8 }}>
              {error}
            </div>
          )}

          <button className="btn btn-primary" type="submit" disabled={busy} style={{ padding: '10px 14px', marginTop: 4 }}>
            {busy
              ? 'Conectando...'
              : mode === 'login'
              ? 'Entrar a Hextapp'
              : 'Crear Cuenta'}
          </button>
        </form>
      </div>
    </div>
  );
}
