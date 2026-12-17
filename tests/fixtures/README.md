# Combat reference messages

`zikel-messages.json` contains original framed S2C logical messages from the
user-provided Zikel capture described in ADR 9. Each entry is a pair of relative
nanosecond timestamp and hexadecimal bytes. It includes damage messages targeting
38153, the local player identity, and spawn/removal messages for the target and
damage sources, including later reuse of summon identifiers.

The bytes were extracted through Aetheris's TCP reconstruction and LZ4 decoder.
Expected totals come independently from the user's Questlog reconciliation:
4,807,725 damage, 482 direct hits, 347 periodic ticks, 13 skill groups.
The full private PCAPNG remains outside Git; `combat_history_reference` provides
an explicitly ignored end-to-end test that can be run when it is available.

# Twitch Drops reference

Les fixtures Sunkwi Twitch Drops et leur validation réelle sont documentées
dans [la documentation de la source](../../docs/twitch-drops.md).

`twitch-drops/time-drops.json`, `subscription-drops.json` et `multi-drops.json`
sont des extraits des trois réponses fournies dans `base-doc/twitchdrops` le
17 décembre 2026. Seul le jeu AION 2 est conservé, sans les inventaires
`liveChannels` ; l’extrait `multi-drops` est enveloppé dans `games` comme la
réponse API complète. Ces fixtures vérifient que `timeBasedDrops` peut contenir
des paliers avec `requiredSubs > 0`, à exclure des récompenses de visionnage.
