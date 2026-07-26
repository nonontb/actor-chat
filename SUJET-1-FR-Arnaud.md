# Projet `chatter`

## Présentation générale

L'objectif de ce projet est de réaliser, en Rust, une application de messagerie
instantanée (*chat*) composée de deux programmes :

- un **serveur** qui gère les comptes utilisateurs, les salons de discussion et
  la diffusion des messages ;
- un **client en ligne de commande** (CLI) qui permet à un utilisateur de se
  connecter au serveur et de discuter dans un salon donné.

Ce projet vise à mettre en pratique l'ensemble des notions abordées en
formation : organisation d'un projet Rust en plusieurs binaires (ou *workspace*),
gestion des erreurs, manipulation de la concurrence ou de l'asynchrone,
sérialisation des données et utilisation de bibliothèques tierces de l'écosystème
`crates.io`.

## Objectifs pédagogiques

À l'issue du projet, vous devez être capable de :

- structurer une application Rust non triviale répartie sur plusieurs binaires ;
- mettre en œuvre une communication réseau entre un client et un serveur ;
- gérer un état partagé entre plusieurs clients connectés simultanément ;
- concevoir et implémenter un protocole d'échange simple mais cohérent ;
- gérer proprement les erreurs et les cas limites (déconnexion, identifiants
  invalides, salon inexistant, etc.) ;
- exploiter des bibliothèques de l'écosystème Rust de manière pertinente.

## Fonctionnalités requises

### 1. Gestion des comptes et authentification

Le serveur doit gérer des **comptes utilisateurs**. Au minimum :

- création d'un compte (identifiant + mot de passe) ;
- authentification d'un utilisateur lors de la connexion ;
- rejet des connexions présentant des identifiants invalides.

Les mots de passe ne doivent **pas** être stockés en clair. On attend au minimum
l'utilisation d'une fonction de hachage adaptée (par exemple via une *crate*
dédiée). La persistance des comptes peut être réalisée simplement (fichier sur
disque, base embarquée, etc.) ; une persistance en mémoire seule est acceptable
dans un premier temps, mais devra être clairement documentée comme telle.

### 2. Salons de discussion

Le serveur doit gérer plusieurs **salons** (*rooms*) :

- un utilisateur authentifié peut rejoindre un salon identifié par un nom ;
- tout message envoyé dans un salon est diffusé à l'ensemble des utilisateurs
  présents dans ce même salon ;
- les messages échangés dans un salon ne doivent pas être visibles depuis les
  autres salons.

La création des salons peut se faire à la demande (un salon est créé
automatiquement lorsqu'un premier utilisateur le rejoint) ou via une liste
prédéfinie : ce choix est laissé libre, mais doit être documenté.

### 2. Smart Bots - alternatif

Le serveur peut gérer l'activation de bots pour effectuer des actions exécutées par
fait par l'IA.

- Un utilisateur peut avec un `/Bot list` connaitre les bots existants
- l'activation peut se faire avec un `/<nom_bot> on|off`
- Une fois activité, l'utilisateur doit être informé des bots actifs des action de
ce dernier

L'activation du Bot est par Utilisateur et/ou Global. La gestion de ce fonctionnement
avec sous sans permission reste libre mais doit être explicitement défini.  

### 3. Client en ligne de commande

Le client est une application CLI. Il peut rester volontairement simple :

- les identifiants (utilisateur, mot de passe) et le salon cible peuvent être
  fournis directement en **arguments de ligne de commande** ;
- une fois connecté et authentifié, l'utilisateur peut :
  - saisir des messages au clavier qui seront envoyés au salon ;
  - voir s'afficher en temps réel les messages des autres participants du salon.

Le client doit gérer correctement la fin de session (commande de sortie,
`Ctrl+C`, ou fermeture de l'entrée standard) et la perte de connexion avec le
serveur.

### 4. Packaging du serveur (Docker)

Le serveur doit pouvoir être **empaqueté dans une image Docker** :

- le projet doit fournir un **`Dockerfile`** permettant de construire l'image du
  serveur (la construction de l'image fait partie des livrables attendus) ;
- un fichier **`docker-compose.yml`** minimal doit permettre de lancer le
  serveur d'une seule commande (par ex. `docker compose up`) ;
- les éventuels paramètres de configuration du serveur (port d'écoute, chemin de
  persistance, etc.) doivent être exposables via le `docker-compose.yml`
  (variables d'environnement, volumes ou ports).

Le client en ligne de commande, lui, n'a pas à être empaqueté dans une image
Docker : il est exécuté directement par l'utilisateur.

### 5. Bibliothèques tierces

Vous êtes encouragés à vous appuyer sur les bibliothèques classiques de
`crates.io` plutôt que de tout réécrire à la main. À titre indicatif, et sans
que cette liste soit imposée :

- analyse des arguments de ligne de commande (par ex. `clap`) ;
- sérialisation / désérialisation des messages (par ex. `serde` avec `serde_json`) ;
- hachage des mots de passe (par ex. `argon2`, `bcrypt`) ;
- gestion du réseau et/ou de l'asynchrone (par ex. `tokio`,
  `tungstenite`/`tokio-tungstenite` pour les WebSockets) ;
- gestion des erreurs (par ex. `anyhow`, `thiserror`).

## Contraintes techniques

- Le projet doit être écrit en **Rust** et compiler avec une *toolchain* stable
  récente.
- Le projet doit s'organiser proprement, par exemple sous forme d'un *workspace*
  Cargo contenant un binaire serveur, un binaire client, et éventuellement une
  bibliothèque partagée pour le protocole et les types communs.
- Le serveur **n'est pas tenu** d'utiliser l'asynchrone : une implémentation
  fondée sur des *threads* (un *thread* par connexion, par exemple) est tout à
  fait acceptable. L'utilisation de l'asynchrone (`async`/`await`) reste
  néanmoins autorisée et bienvenue pour qui souhaite l'explorer.
- **Aucun protocole d'échange n'est imposé** entre le client et le serveur. Vous
  êtes libres de concevoir un protocole *ad hoc*, par exemple des messages JSON
  échangés sur une connexion TCP ou sur une *WebSocket*. Le protocole choisi
  doit simplement être cohérent et documenté.

## Indications sur le protocole

Le protocole est laissé à votre conception. Quelques pistes :

- définir un ensemble de messages typés (par ex. `Login`, `JoinRoom`, `\Bot`,
  `SendMessage`, `IncomingMessage`, `Error`, ...) ;
- sérialiser ces messages dans un format texte ou binaire (JSON est un choix
  simple et lisible pendant le développement) ;
- prévoir un message d'erreur explicite pour signaler au client les échecs
  (authentification refusée, salon invalide, etc.).

Penser dès le départ à factoriser les définitions de ces messages dans une
*crate* partagée entre le client et le serveur évite la duplication et garantit
la cohérence.

## Extensions facultatives

Si le temps le permet, vous pouvez enrichir le projet, par exemple :

- liste des salons disponibles et des utilisateurs présents dans un salon ;
- messages privés entre deux utilisateurs ;
- historique des messages d'un salon (persistance et rejeu à la connexion) ;
- chiffrement de la communication (TLS) ;
- gestion des droits (administrateur, modération d'un salon) ;
- déconnexion / reconnexion automatique du client ;
- une interface en mode texte plus riche (TUI) côté client.

## Livrables attendus

- Le **code source** complet du projet, organisé et compilable (`cargo build`).
- Un **`Dockerfile`** permettant de construire l'image du serveur, ainsi qu'un
  **`docker-compose.yml`** minimal permettant de le lancer.
- Un fichier **README** expliquant :
  - comment compiler et lancer le serveur et le client, y compris le lancement
    du serveur via Docker (`docker compose up`) ;
  - les choix techniques principaux (protocole, persistance, concurrence) ;
  - les fonctionnalités implémentées et, le cas échéant, les limitations
    connues.
- Le code doit être **lisible et commenté** là où c'est utile, et passer
  `cargo fmt` et `cargo clippy` sans avertissement majeur.

## Critères d'évaluation

L'évaluation portera notamment sur :

- la **qualité du code** Rust : organisation, lisibilité, idiomatique du langage ;
- la **robustesse** : gestion des erreurs et des cas limites, comportement en
  cas de déconnexion ;
- la **pertinence des choix techniques** et de l'usage des bibliothèques ;
- la **qualité de la documentation** fournie ;
- la **couverture fonctionnelle** (comptes, authentification, salons, échange de
  messages).
