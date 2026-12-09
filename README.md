# Zeno City Launcher

Der offizielle Launcher für [Zeno City](https://zenocity.cc), einen deutschen FiveM-Roleplay-Server. Er prüft, ob alles für den Server da ist, installiert Fehlendes und verbindet dich mit einem Klick.

## Was der Launcher macht

- findet GTA V (Steam, Epic, Rockstar) und warnt, wenn nur die Enhanced-Version installiert ist
- installiert FiveM, TeamSpeak 3 und das YaCA-Voice-Plugin, Discord auf Wunsch
- hält YaCA aktuell, die Version kommt direkt von yaca.systems
- startet TeamSpeak und FiveM zusammen und verbindet mit Zeno City
- zeigt, wie viele Spieler gerade online sind
- leert den FiveM-Cache, wenn der Download hängt
- aktualisiert sich selbst über GitHub Releases

Nur Windows 10 und 11, 64 Bit. Alle Downloads kommen von den offiziellen Seiten der Hersteller.

## Starten

[Zeno-City-Launcher.exe](../../releases/latest/download/Zeno-City-Launcher.exe) herunterladen und starten. Es gibt keine Installation, die Datei ist der Launcher. Admin-Rechte braucht nur die TeamSpeak-Installation.

## Entwickeln

Voraussetzungen: Node.js 24, Rust (stable, MSVC) und die Visual Studio Build Tools mit Windows SDK.

```sh
npm ci
npm run tauri dev
```

Server-Adressen und Download-Quellen stehen in `src-tauri/src/config.rs`, die Links im Fenster in `src/config.ts`.

## Neue Version veröffentlichen

```sh
npm version patch
git push --follow-tags
```

`npm version` setzt die Version und legt den Tag an. Der Tag startet den Release-Workflow: GitHub baut die `.exe`, signiert sie mit minisign und veröffentlicht sie zusammen mit `latest.json`. Laufende Launcher sehen das Update beim nächsten Start, laden die neue Datei, prüfen die Signatur und ersetzen sich selbst.

Für die Signatur braucht das Repository das Secret `TAURI_SIGNING_PRIVATE_KEY` (bei einem Schlüssel mit Passwort zusätzlich `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`). Der öffentliche Schlüssel steht in `src-tauri/src/config.rs`. Geht der private Schlüssel verloren, bekommen bestehende Launcher keine Updates mehr.

## Lizenz

MIT
