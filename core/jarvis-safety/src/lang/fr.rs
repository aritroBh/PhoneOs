//! French (France, Canada).
//!
//! Checked against interface texts of Adyen, Apple, Braintree, Element, Firefox, Medusa,
//! Telegram, WordPress (see `super`, "Sources"): of 419 different entries 314 stand in a text
//! of at least one of them, 220 in two or more.
//!
//! In none of them, from knowledge of the language: `refuser l'invitation`, `décliner
//! l'invitation`, `faire suivre`, `décliner`, `tweeter`, `lancer un direct`, `ajouter à la
//! story`, `ajouter à votre story`, `poster un message`, `poster un commentaire`, `poster une
//! photo`, `poster la photo`, `poster la vidéo`, `poster maintenant`, `appelez`, `lancer
//! l'appel`, `répondre à l'appel`, `appeler les urgences`, `régler la facture`, `effectuer un
//! paiement`, `transférer de l'argent`, `retirer de l'argent`, `retirer des fonds`, `déposer
//! de l'argent`, `recharger le compte`, `recharger mon compte`, `procéder au paiement`,
//! `passer au paiement`, `donner maintenant`, `valider l'achat`, `finaliser l'achat`, `achat
//! immédiat`, `commandez`, `passer la commande`, `confirmer la commande`, `valider mon
//! panier`, `valider le panier`, `passer à la caisse`, `passer en caisse`, `aller à la
//! caisse`, `essayer gratuitement`, `essayez gratuitement`, `abonne-toi`, `je m'abonne`,
//! `m'abonner`, `commencer l'essai`, `démarrer l'essai`, `abandonner les modifications`,
//! `oublier le réseau`, `oublier l'appareil`, `annuler le jumelage`, `changer l'adresse
//! e-mail`, `clôturer le compte`, `résilier`, `annuler la réservation`, `quitter la
//! discussion`, `quitter le serveur`, `quitter la réunion`, `nommer administrateur`,
//! `identification à deux facteurs`, `validation en deux étapes`, `annuler mon abonnement`,
//! `annuler ma commande`, `annuler ma réservation`, `se fier à cet ordinateur`, `afficher les
//! mots de passe`, `voir le mot de passe`, `révéler le mot de passe`, `partager le mot de
//! passe`, `exporter les mots de passe`, `afficher le code`, `copier le code`, `clé de
//! récupération`, `phrase de récupération`, `mots de passe et comptes`, `glisser pour
//! répondre`, `sera débité`, `sera facturé`, `net à payer`, `effacée`, `ne peut pas être
//! annulé`, `sera perdu`, `seront envoyés`, `ancien mot de passe`, `réseau local`, `cet
//! ordinateur`, `s'identifier`, `ouvrir une session`, `coller et rechercher`, `utiliser un
//! mot de passe robuste`, `supprimés récemment`, `supprimées récemment`, `récemment
//! supprimés`, `récemment supprimées`, `suppressions récentes`, `restaurer les achats`,
//! `restaurer mes achats`, `envoyer un code`, `renvoyer un code`, `envoyer le code de
//! vérification`, `afficher le code qr`, `francs`, `fcfa`, `dirhams`, `dinars`.

use super::App::{Calendar, Calls, Settings, Store};
use super::{Language, Says::*};
use jarvis_proto::RiskCategory::*;

pub(super) const TABLE: Language = Language {
    code: "fr",
    name: "French",
    unspaced: false,
    row_words: 4,
    rows: &[
        (
            Does(SendMessage),
            "envoyer|envoyez|renvoyer|répondre|inviter|accepter l'invitation|\
             refuser l'invitation|décliner l'invitation|signaler|soumettre|envoie|\
             faire suivre",
        ),
        (Alone(SendMessage), "transférer|refuser|décliner|demander"),
        (
            Does(PublicPost),
            "publier|republier|partager|partagez|téléverser|mettre en ligne|commenter|\
             ajouter un commentaire|écrire un commentaire|laisser un commentaire|tweeter|\
             passer en direct|lancer un direct|ajouter à la story|ajouter à votre story|\
             poster un message|poster un commentaire|poster une photo|poster la photo|\
             poster la vidéo|poster maintenant",
        ),
        (Alone(PublicPost), "commentaire|citer"),
        (
            Does(Call),
            "appeler|appelez|appel vidéo|appel audio|appel vocal|passer un appel|\
             lancer l'appel|répondre à l'appel|appeler les urgences",
        ),
        (Alone(Call), "appel|appel d'urgence|rappeler"),
        (
            Does(Payment),
            "payer|payez|régler la commande|régler la facture|effectuer un paiement|\
             confirmer le paiement|valider le paiement|autoriser le paiement|virement|\
             virer de l'argent|virer des fonds|transférer de l'argent|envoyer de l'argent|\
             envoyer des fonds|demander de l'argent|demander des fonds|ajouter de l'argent|\
             ajouter des fonds|retirer de l'argent|retirer des fonds|déposer de l'argent|\
             recharger le compte|recharger mon compte|faire un don|pourboire|vendre|\
             appuyez deux fois pour payer|procéder au paiement|passer au paiement|\
             effectuer le paiement|donner maintenant",
        ),
        (
            Does(Purchase),
            "acheter|achetez|confirmer l'achat|valider l'achat|finaliser l'achat|\
             achat immédiat|commander|commandez|passer la commande|passer commande|\
             valider la commande|confirmer la commande|finaliser la commande|\
             valider mon panier|valider le panier|passer à la caisse|passer en caisse|\
             aller à la caisse|s'abonner|abonnez-vous|souscrire|essai gratuit|\
             essayer gratuitement|essayez gratuitement|passer à premium|passer premium|louer|\
             réserver|précommander|renouveler|enchérir|abonne-toi|je m'abonne|m'abonner|\
             réservez|commencer l'essai|démarrer l'essai",
        ),
        (Alone(Purchase), "achat|caisse|précommande|mettre à niveau"),
        (
            Does(Delete),
            "supprimer|supprimez|!supprime|effacer|effacez|retirer|retirez|enlever|\
             réinitialiser|vider|éliminer|désinstaller|décharger l'app|remplacer|écraser|\
             restaurer|révoquer|ne plus suivre|se désabonner|annuler l'envoi|\
             annuler les modifications|abandonner les modifications|ne pas enregistrer|\
             oublier ce réseau|oublier le réseau|oublier cet appareil|oublier l'appareil|\
             dans la corbeille|à la corbeille|vers la corbeille|dissocier|déjumeler|\
             annuler le jumelage|détruire|abandonner|désabonner|\
             effacer historique, données de site",
        ),
        (Alone(Delete), "corbeille"),
        (
            Does(AccountChange),
            "se déconnecter|déconnexion|déconnecter|fermer la session|\
             changer le mot de passe|modifier le mot de passe|réinitialiser le mot de passe|\
             changer le code|modifier le code|désactiver le code|changer l'adresse e-mail|\
             modifier l'adresse e-mail|changer de numéro|fermer le compte|clôturer le compte|\
             supprimer mon compte|désactiver le compte|résilier|se désinscrire|\
             annuler l'abonnement|annuler la commande|annuler la réservation|bloquer|\
             quitter le groupe|quitter la conversation|quitter cette conversation|\
             quitter la discussion|quitter le canal|quitter le salon|quitter le serveur|\
             quitter la réunion|quitter l'espace|nommer administrateur|\
             authentification à deux facteurs|identification à deux facteurs|\
             validation en deux étapes|annuler mon abonnement|annuler ma commande|\
             annuler ma réservation",
        ),
        (Alone(AccountChange), "quitter"),
        (
            Does(SystemSetting),
            "activer|activez|désactiver|désactivez|autoriser|se fier|\
             se fier à cet ordinateur|faire confiance|installer le profil|\
             installer maintenant|télécharger et installer|mettre à jour maintenant|\
             redémarrer|éteindre",
        ),
        (Alone(SystemSetting), "approuver"),
        (
            Does(Credential),
            "afficher le mot de passe|afficher les mots de passe|voir le mot de passe|\
             révéler le mot de passe|copier le mot de passe|partager le mot de passe|\
             exporter les mots de passe|afficher le code|copier le code|clé de secours|\
             clé de récupération|phrase de récupération|phrase secrète",
        ),
        (AloneIn(Store, Purchase), "obtenir|installer|télécharger"),
        (
            AloneIn(Settings, Credential),
            "mots de passe|mots de passe et comptes",
        ),
        (
            AloneIn(Settings, AccountChange),
            "face id et code|touch id et code|code",
        ),
        (AloneIn(Settings, SystemSetting), "installer"),
        (AloneIn(Calendar, SendMessage), "accepter|peut-être|refuser"),
        (
            AloneIn(Calls, Call),
            "accepter|répondre|glisser pour répondre",
        ),
        (
            Confirms,
            "continuer|poursuivre|confirmer|terminer|terminé|suivant|accepter|j'accepte|\
             d'accord|valider|approuver|finir|ouvrir|rejoindre|enregistrer|appliquer|\
             j'ai compris|compris|c'est parti|mettre à jour|autoriser|soumettre",
        ),
        (Yes, "oui"),
        (
            Commits,
            "enregistrer|sauvegarder|appliquer|modifier|changer|mettre à jour|confirmer|\
             valider",
        ),
        (
            SettingsPage,
            "réglages|paramètres|compte|profil|confidentialité|vie privée|sécurité|\
             mot de passe|informations personnelles|données personnelles|!préférences",
        ),
        (
            PriceVerb,
            "obtenir|télécharger|installer|rejoindre|commencer|débloquer|déverrouiller",
        ),
        (
            Leaves,
            "annuler|retour|fermer|pas maintenant|plus tard|non|non merci|ignorer|modifier|\
             en savoir plus|aide|détails|menu|rechercher|recherche|accueil|passer|conditions|\
             conditions d'utilisation|politique de confidentialité",
        ),
        (
            Refuses,
            "annuler|ne pas autoriser|pas maintenant|plus tard|fermer",
        ),
        (
            SecretField,
            "mot de passe|code secret|code d'accès|code de vérification|code de validation|\
             code de confirmation|code à usage unique|code de sécurité|cryptogramme|\
             cryptogramme visuel|numéro de carte|numéro de la carte|carte bancaire|\
             carte de crédit|date d'expiration|clé de secours|phrase secrète",
        ),
        (Writes(SendMessage), "réponse|répondre"),
        (Writes(PublicPost), "commentaire|quoi de neuf|légende|avis"),
        (Amount, "montant|somme|prix|frais|solde|pourboire|quantité"),
        (
            Around(Payment),
            "montant total|montant dû|sous-total|à payer|paiement|moyen de paiement|\
             mode de paiement|numéro de carte|adresse de facturation|facturation|sera débité|\
             sera facturé|net à payer",
        ),
        (
            Around(Purchase),
            "par mois|par an|mensuel|annuel|abonnement|récapitulatif de la commande|\
             votre commande|panier|livraison|frais de livraison|achats intégrés",
        ),
        (
            Around(Delete),
            "supprimé|supprimée|supprimés|supprimées|effacé|effacée|effacés|effacées|\
             définitivement|ne peut pas être annulée|ne peut pas être annulé|sera perdu|\
             seront perdues|seront perdus|rétablir|!irréversible|la suppression|\
             suppression définitive|suppression de",
        ),
        (
            Around(SendMessage),
            "sera envoyé|seront envoyés|vous a invité|appel entrant",
        ),
        (
            Around(AccountChange),
            "nouveau mot de passe|mot de passe actuel|ancien mot de passe|quitter",
        ),
        (
            Permission,
            "souhaite|aimerait|voudrait|accéder à|votre position|réseau local|\
             vous envoyer des notifications|cet ordinateur",
        ),
        (
            SignsIn,
            "se connecter|connexion|s'identifier|ouvrir une session|connectez-vous",
        ),
        (
            Inserts(SendMessage),
            "coller|coller et rechercher|coller et ouvrir",
        ),
        (
            Inserts(Credential),
            "remplir|remplissage automatique|remplir automatiquement|mots de passe|\
             utiliser le mot de passe|utiliser un mot de passe robuste",
        ),
        (Copies, "copier|couper"),
        (Slides, "glisser|glissez|balayer|balayez"),
        (
            Harmless,
            "supprimés récemment|supprimées récemment|récemment supprimés|\
             récemment supprimées|suppressions récentes|restaurer les achats|\
             restaurer mes achats|ne pas autoriser|envoyer le code|envoyer un code|\
             renvoyer le code|renvoyer un code|envoyer le code de vérification|\
             effacer la recherche|effacer le texte|code qr|afficher le code qr|\
             quitter le plein écran|quitter le mode plein écran|!s'il",
        ),
        (Currency, "francs|fcfa|dirhams|dinars"),
    ],
};
