# Actor-Chat — Documentation Technique

## Introduction

Actor-Chat est un projet de certification Rust réalisé à l'issue d'une formation de 3 jours avec l'organisme Cenotélie.
L'objectif est de mettre en œuvre une application de chat combinant une API HTTP classique (login, register) et une communication temps réel via WebSocket.

### Historique  du projet : de `blabla-chat` à `actor-chat`

Le projet a connu deux itérations majeures avant d'atteindre son architecture actuelle.

**Version 1 — `blabla-chat`**

La première version du projet s'appuyaiti seulement sur [Warp](https://docs.rs/warp/latest/warp/) comme framework HTTP central.
J'ai choisi Warp car il a acquis une certaine renomée pour la simplicité de son système de `Filter`s composables. Cela m'a rappelé l'écosystème Scala et sa philosophie de composition que j'ai beaucoup apprécié.
Les premiers endpoints développés étaient dans cette version étaient `health` `login`, `register`, mais aucune communication WebSocket.

J'ai fait le choix de créer une `ChatApp` avec un `state` à l'intérieur.
Je suis assez vite tombé dans un bourbier entre le **borrowing** et les **lifetimes** avec le passage par référence dans mes filtres Warp. J'ai été contraint de tout passer sur un lifetime `'static` pour parvenir à faire compiler. J'ai ensuite  plus ou moins réussi à trouver un fonctionnement avec l'aide de l'IA et l'utilisation des pointers `Arc` et `Mutex`.
Mais j'ai passé pas mal de temps et j'avais cette idée que j'étais mal parti.

**Version 2 — `actor-chat` (Actor Pattern)**

Après quelques recherches pour trouver quelque chose de plus simple à mes yeux, je suis tombé sur un post d'Alice Rhyhl qui présente le **pattern actor**. Cela me rappelait le framework Akka de l'ecosystème Scala.
Je trouve ce pattern assez élégant même si la communication par Channel n'est pas forcément si facile à assimiler.
Le gros avantage est que contrairement à mon Concept de `ChatApp`, chaque actor handle est `clonable`, ce qui permet de prendre l'`ownership` d'une copie dans chaque `warp` filter. Je n'avais donc plus à gérer les **lifetimes** ou des structures complexes comme `Arc<Mutex<>>``.
Cela m'apportait une bien meilleure séparation des concepts.
J'ai porté très facilement les endpoints `health`, `login` et `register`
A partir de ce moment, j'ai aussi beaucoup plus utlisé l'IA en assistant de code.

## Stack Technique

> **Placeholder** — à compléter avec les versions exactes de chaque dépendance (voir `Cargo.toml`).

| Librairie | Rôle |
|---|---|---|
| `warp` | Transports HTTP |
| `sqlx` | Accès DB - Vérification à la compilation |
| `sqlite` | Base de données embarquée |
| `thiserror` | Typage des erreurs (couche DB) |
| `anyhow` | Gestion simplifiée des erreurs (couche `main`) |
| `serde` \ ` serde_json` | Sérialisation \ Jsoni - Protocol client - serveur |
| `tokio` | Runtime asynchrone |
| `tokio-tungstenite` | Gestion des WebSockets |
| `<canal std / mpsc>` | Communication Handle ↔ Acteur |

A posteriori, je pense que le framework HTTP `Actix` est un choix pertinent car `warp` ne semble plus évolué.

## Structure du projet

Le projet est structuré en un workspace Cargo découpé en plusieurs crates :
| Crate | Role |
|---|---|
| `crates/model` | Domain model partagé entre le client et le server |
| `crates/db` | Couche de persistence  |
| `crates/server` | Warp + Actor Chat Server |
| `crates/client` | CLI client |
| `migrations` | script pour initialiser la DB |

## Client

`crates/client` est un CLI interactif nommé **`chatter`**, construit avec [`clap`](https://docs.rs/clap) et [`tokio`](https://tokio.rs).

### Démarrage

Le client s'authentifie via HTTP avant d'ouvrir la connexion WebSocket. L'option `--register` permet de créer un compte à la volée.

```bash
# Connexion simple sur une room
client --login alice --password secret --room general

# Création de compte + rejoindre plusieurs rooms
client --login alice --password secret --room general --room random --register

# Serveur distant
client --host 192.168.1.10 --port 9000 --login alice --password secret --room general
```

**Arguments CLI :**

| Argument | Défaut | Description |
|---|---|---|
| `--host` | `127.0.0.1` | Adresse du serveur |
| `--port` | `8888` | Port du serveur |
| `--login` | *(requis)* | Nom d'utilisateur |
| `--password` | *(requis)* | Mot de passe |
| `--room` | *(requis, répétable)* | Room(s) à rejoindre au démarrage |
| `--register` | `false` | Crée le compte avant de se connecter |

### Commandes interactives

Une fois connecté, l'utilisateur tape des commandes dans le terminal :

| Commande | Description |
|---|---|
| `/join <room>` | Rejoindre une room |
| `/leave <room>` | Quitter une room |
| `/msg <room> <texte>` | Envoyer un message dans une room spécifique |
| `<texte>` | Envoi direct si une seule room est rejointe |
| `/rooms` | Lister les rooms actuellement rejointes |
| `/help` | Afficher l'aide |
| `/quit` | Se déconnecter et quitter |

### Comportement à la déconnexion

- `Ctrl+C` ou `/quit` déclenche un logout HTTP propre avant de fermer le processus.
- Les erreurs de logout sont loggées mais n'empêchent pas la sortie.

## Server

### Le Pattern Actor

L'article d'Alice Rhyl à l'origine de cette version: [Actors with Tokio](https://ryhl.io/blog/actors-with-tokio/)

### Erreurs

La gestion des erreurs reposent sur 2 stratégies qui utilisent les 2 librairies:

- **`thiserror`**: Dans la couche `db` pour typer précisément les erreurs issues de la base de données et ajouter une sémantique permettant d'applique un code HTTP correcte.(`NotFound`, `NotAuthorized`,...).
- **`anyhow`** — utilisé dans `main` pour simplifier la propagation des erreurs.

La hiérarchie des Erreurs est basique avec un conversion des erreurs techniques (`DBError`, `BCryptError`,...) -> Erreur métier (`ActorError`).

`ActorError` est compatible avec les `Rejection` du framework `warp` qui permet une conversion centralisée dans `main` vers les erreurs HTTP correspondantes

### Asynchrone

Le runtime **Tokio** assure l'exécution asynchrone de l'ensemble du serveur : traitement des requêtes HTTP, exécution des acteurs (chacun sous forme de tâche `tokio::spawn`), et gestion des connexions WebSocket via `tokio-tungstenite`.

### Sessions

La gestion des sessions est basique et repose sur un Token valide pour 24h stocké en base de données par login réussi de l'utilisateur.

```mermaid
sequenceDiagram
  participant C as Client
  participant S as Server (HTTP)
  participant DA as DBActor
  participant DB as SQLite (table sessions)
  C->>S: POST /login
  S->>DA: Create session (token, expires_at = now + 24h)
  DA->>DB: INSERT session
  DA-->>S: Token
  S-->>C: 200 OK + token
  Note over C,DB: Requêtes HTTP ultérieures
  C->>S: Requête + token
  S->>DA: Validate session(token)
  DA->>DB: SELECT session WHERE token AND expires_at > now
  DB-->>DA: Session valide / expirée
  DA-->>S: Résultat
```

La gestion des sessions est indépendantes du Websocket => Si l'on ne repasse pas par le endpoint `/ws` et que la websocket reste ouverte. La session peut durer plus de 24h. La session est effectivement supprimée lorsque l'utilisateur utilise `/quit`.

Toutes les sessions sont supprimées lorsque le server est arrêté.

### Rooms

Les `rooms` permettent la communication  en regroupant plusieurs utilisateurs autour d'un canal de messages partagés, géré par un acteur dédié.
Si un utlisateur se deconnecte et se reconnecte à une `room`. L'historique des messages est rattrapé depuis sa dernière connection.

**Les commandes disponibles pour les rooms**

| Situation                        | Comportement                                 |
|----------------------------------|----------------------------------------------|
| `/join <room>` room inconnue     | `create_room()` + `add_member()`             |
| `/join <room>` room existante    | `add_member()` uniquement                    |
| Multi-room                       | ✅ plusieurs rooms simultanées par connexion |
| `/leave <room>` membres restants | `remove_member()` + `update_last_seen()`     |
| `/leave <room>` dernier membre   | idem + `delete_room()`                       |
| `/quit`                          | leave all rooms → `delete_session()`         |


Diagramme de séquence pour l'utilisation des rooms

```mermaid
sequenceDiagram
    actor User
    participant Client
    participant Server
    participant ChatActor
    participant DB

    User->>Client: /join general

    Client->>Server: WS ClientEvent::Join { room_name: "general" }
    Server->>ChatActor: ChatMessage::Join { room_name, login }

    ChatActor->>DB: find_by_name("general")
    alt room n'existe pas
        DB-->>ChatActor: Err
        ChatActor->>DB: create_room("general")
        DB-->>ChatActor: Room { id, name }
    else room existe
        DB-->>ChatActor: Room { id, name }
    end

    ChatActor->>DB: add_member(room_id, login)
    DB-->>ChatActor: Member { last_seen_at }
    ChatActor->>DB: find_since(room_id, last_seen_at)
    DB-->>ChatActor: missed messages
    ChatActor-->>Server: JoinResult { room_id, receiver, missed }
    Server-->>Client: ChatEvent::Joined + History (missed)
    Client-->>User: ✓ joined #general

    Note over User,DB: L'utilisateur peut joindre plusieurs rooms simultanément

    User->>Client: /msg general hello
    Client->>Server: WS ClientEvent::Message { room_id, content }
    Server->>ChatActor: ChatMessage::Send { login, room_id, content }
    ChatActor->>DB: create_message(room_id, login, content)
    DB-->>ChatActor: Message
    ChatActor->>Server: broadcast ChatEvent::Message
    Server-->>Client: ChatEvent::Message (tous les membres)

    User->>Client: /leave general
    Client->>Server: WS ClientEvent::Leave { room_id }
    Server->>ChatActor: ChatMessage::Leave { room_id, login }
    ChatActor->>DB: update_last_seen(room_id, login)
    ChatActor->>DB: remove_member(room_id, login)
    ChatActor->>DB: count_members(room_id)

    alt dernier membre
        DB-->>ChatActor: 0
        ChatActor->>DB: delete_room(room_id)
        DB-->>ChatActor: ok
        ChatActor-->>Server: room supprimée
    else membres restants
        DB-->>ChatActor: n > 0
        ChatActor-->>Server: ok
    end

    Server-->>Client: ChatEvent::Left
    Client-->>User: ✓ left #general

    User->>Client: /quit
    Client->>Server: WS ClientEvent::Leave (toutes les rooms)
    Client->>Server: POST /user/logout
    Server->>DB: delete_session(session_id)
    DB-->>Server: ok
    Server-->>Client: 200 OK
```

## Messages

**Les commandes et comportements liés aux messages**

| Situation                                        | Comportement                                                              |
|--------------------------------------------------|---------------------------------------------------------------------------|
| `/msg <room> <content>`                          | `create_message()` + broadcast `ChatEvent::Message` à tous les membres   |
| `/join <room>` ou reconnexion (rattrapage)        | `find_since(room_id, last_seen_at, 200)` — messages manqués depuis `last_seen_at` |
| Message reçu (destinataire)                      | `ChatEvent::Message { id, from, room_id, content, at }` poussé via WS    |

## Configuration

La configuration du serveur se fait au démarrage via un fichier `.env` à la racine du projet.

| Variable | Valeur par défaut | Description |
|---|---|---|
| `HOST` | `"0.0.0.0"` | Adresse du serveur HTTP/WebSocket |
| `PORT` | `8888` | Port exposé |
| `DATABASE_URL` | `sqlite:./db/blablah.db` | Chemin BD SQLite (créée automatiquement si absente) |

**Exemple minimal `.env` :**

```env
HOST="0.0.0.0"
PORT=8888
DATABASE_URL=sqlite:./db/blablah.db
```

> Les trois variables sont **obligatoires** : le serveur échoue au démarrage  si l'une d'elles est absente.

## Makefile

| Target | Commande | Description |
|---|---|---|
| `setup` | `make setup` | Crée le dossier `db/`, initialise la base SQLite et applique les migrations (`sqlx`) |
| `check` | `make check` | Vérifie la compilation sans produire de binaire (`cargo check`) |
| `build` | `make build` | Compile l'ensemble du workspace (`cargo build`) |
| `test` | `make test` | Exécute tous les tests du workspace (`cargo test --workspace`) |
| `coverage` | `make coverage` | Génère un rapport de couverture HTML via `cargo-llvm-cov` → `target/llvm-cov/html/index.html` |
| `run` | `make run` | Lance le serveur (`cargo run -p server`) — requiert `sqlx-cli` |
| `docker-build` | `make docker-build` | Compile le binaire pour la cible `DOCKER_TARGET_ARCH` (défaut : `x86_64`) puis construit l'image Docker/Podman |
| `docker-up` | `make docker-up` | Exécute `docker-build` puis démarre le conteneur via `docker compose up -d` |

**Variables d'environnement Makefile :**

| Variable | Défaut | Description |
|---|---|---|
| `DOCKER_TARGET_ARCH` | `x86_64-unknown-linux-gnu` | Architecture cible pour la cross-compilation Docker |
| `CARGO_BUILD` | `cross` si disponible, sinon `cargo` | Outil de build utilisé pour la compilation |
| `DOCKER` | `docker` si disponible, sinon `podman` | Runtime de conteneur utilisé |

## Demo

Le script `demo.sh` simule l'enregistrement / login + communication entre deux utilisateur `alice` et `bob`. Il lance automatiquement un server et deux client dans un terminal découpé en trois panneaux **tmux**.

**Scénario joué :**

1. Alice s'inscrit et rejoint `#general` **et** `#random` au démarrage (démo multi-room)
2. Bob s'inscrit et rejoint uniquement `#general`
3. Alice envoie un message dans `#general` → Bob le reçoit
4. Alice envoie un message dans `#random` → Bob **ne le reçoit pas**
5. Bob fait `/join random` en live → il reçoit ensuite les messages d'Alice dans `#random`
6. Bob utilise `/rooms` pour lister ses rooms actives
7. Bob quitte `#general` avec `/leave` — le texte brut est alors auto-routé vers `#random`
8. Les deux utilisateurs se déconnectent proprement avec `/quit`

**Pré-requis :**

| Pré-requis | Détail |
|---|---|
| `tmux` | Gestionnaire de terminal pour le layout multi-panneaux |
| Dossier `db/` + migrations | Initialisé automatiquement par le script (`make setup`) |
| Binaires compilés | `cargo build --workspace` doit avoir été exécuté au préalable |

**Lancement :**

```bash
cargo build --workspace
bash demo.sh
```

> Le script réinitialise la base à chaque exécution (suppression de `db/blablah.db`) et attend que le serveur réponde sur `/health` avant de démarrer les clients.

