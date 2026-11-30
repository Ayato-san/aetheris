import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from publish_game_data import publish


class PublicationTests(unittest.TestCase):
    def manifest(self, revision=3):
        return {"revision": revision, "files": [
            {"path": "data.sqlite", "kind": "catalogue"},
            {"path": "reader.json", "kind": "reader_profile"},
            {"path": "NOTICE.txt", "kind": "notice"}]}

    def test_independent_publication_uploads_payloads_before_signed_metadata(self):
        calls = []

        def run(*args):
            calls.append(args)
            return json.dumps(self.manifest()) if args[1] == 'verify-resources' else ''

        with patch('publish_game_data.run', side_effect=run), patch('publish_game_data.release', return_value=None):
            publish('Ayato-san/Aetheris', 'game-data-global', '3', Path('bundle'), 'tool', 'a' * 40)
        uploads = [c for c in calls if c[:3] == ('gh', 'release', 'upload')]
        self.assertEqual([c[3] for c in uploads], ['game-data-global-r3', 'game-data-global', 'game-data-global'])
        self.assertTrue(any(str(p).endswith('data.sqlite') for p in uploads[1]))
        self.assertFalse(any(str(p).endswith('resources.json') for p in uploads[1]))
        self.assertTrue(any(str(p).endswith('resources.sig') for p in uploads[2]))
        self.assertFalse(any('v3' in c for c in calls))

    def test_authenticated_channel_revision_prevents_a_publisher_rollback(self):
        calls = []

        def run(*args):
            calls.append(args)
            if args[1] == 'verify-resources':
                return json.dumps(self.manifest())
            if args[1] == 'verify-resource-manifest':
                return json.dumps(self.manifest(4))
            return ''

        with patch('publish_game_data.run', side_effect=run), patch('publish_game_data.release', return_value={'draft': False}):
            with self.assertRaisesRegex(ValueError, 'rollback'):
                publish('Ayato-san/Aetheris', 'game-data-global', '3', Path('bundle'), 'tool', 'a' * 40)
        self.assertFalse(any(c[:3] == ('gh', 'release', 'upload') for c in calls))

    def test_invalid_revision_channel_or_missing_capabilities_prevents_publication(self):
        for channel, revision, manifest in [('stable', '3', self.manifest()), ('game-data-global', '4', self.manifest()), ('game-data-global', '3', {'revision': 3, 'files': []})]:
            with patch('publish_game_data.run', return_value=json.dumps(manifest)), patch('publish_game_data.release') as lookup:
                with self.assertRaises(ValueError):
                    publish('Ayato-san/Aetheris', channel, revision, Path('bundle'), 'tool', 'a' * 40)
                lookup.assert_not_called()


if __name__ == '__main__':
    unittest.main()
