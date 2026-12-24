"""Controls for the commit identity admission check."""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0,str(Path(__file__).resolve().parent))
import check_commit_identity as identity
import check_publication as publication

OWNER=('Synthetic Owner',identity.OWNER_EMAIL)
ACTIONS=('github-actions[bot]',identity.ACTIONS_EMAIL)
PLATFORM=('GitHub',identity.PLATFORM_COMMITTER_EMAIL)
OTHER=('Synthetic Other','other@example.invalid')
# The form that resolved to an unrelated account: a login-only noreply address.
LOGIN_ONLY=('Synthetic Agent','synthetic-agent@users.noreply.github.com')

def raw(author=OWNER,committer=OWNER,message='Synthetic change\n',extra=b''):
    return (b'tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\n'
            +('author %s <%s> 1700000000 +0000\n'%author).encode()
            +('committer %s <%s> 1700000000 +0000\n'%committer).encode()
            +extra+b'\n'+message.encode())

class CommitObjectControls(unittest.TestCase):
    def test_owner_actions_and_platform_merges_are_admitted(self):
        for author,committer in [(OWNER,OWNER),(OWNER,PLATFORM),(ACTIONS,ACTIONS),(ACTIONS,PLATFORM),(OWNER,ACTIONS)]:
            with self.subTest(author=author[0],committer=committer[0]):
                self.assertEqual(identity.commit_problems(raw(author,committer)),[])

    def test_owner_address_matches_the_publication_boundary(self):
        self.assertEqual(identity.OWNER_EMAIL,publication.OWNER_EMAIL)

    def test_other_authors_and_committers_are_refused(self):
        for other in (OTHER,LOGIN_ONLY,('Synthetic Owner','owner@example.invalid')):
            with self.subTest(email=other[1]):
                self.assertEqual(identity.commit_problems(raw(author=other)),[identity.UNAPPROVED_AUTHOR])
                self.assertEqual(identity.commit_problems(raw(committer=other)),[identity.UNAPPROVED_COMMITTER])

    def test_platform_address_is_a_committer_only(self):
        self.assertEqual(identity.commit_problems(raw(author=PLATFORM)),[identity.UNAPPROVED_AUTHOR])

    def test_approved_address_is_matched_exactly(self):
        for email in (identity.OWNER_EMAIL.upper(),' '+identity.OWNER_EMAIL,identity.OWNER_EMAIL+'.invalid',
                      'c-a-t-f-o-o-d@users.noreply.github.com',''):
            with self.subTest(email=email):
                self.assertEqual(identity.commit_problems(raw(author=('Synthetic Owner',email))),[identity.UNAPPROVED_AUTHOR])

    def test_name_cannot_carry_an_approved_address(self):
        # Git reads the first address; neither order may present the approved one.
        for spoof in (('Synthetic <%s>'%identity.OWNER_EMAIL,'other@example.invalid'),
                      ('Synthetic <other@example.invalid>',identity.OWNER_EMAIL)):
            with self.subTest(name=spoof[0]):
                self.assertEqual(identity.commit_problems(raw(author=spoof)),[identity.UNAPPROVED_AUTHOR])
                self.assertEqual(identity.commit_problems(raw(committer=spoof)),[identity.UNAPPROVED_COMMITTER])

    def test_attribution_trailers_are_refused_wherever_they_appear(self):
        for message in ('Synthetic change\n\nCo-authored-by: Synthetic Other <other@example.invalid>',
                        'Synthetic change\n\nCO-AUTHORED-BY: Synthetic Other <other@example.invalid>\n',
                        'Synthetic change\n\n  co-authored-by : Synthetic Other <other@example.invalid>\n\nLater text.\n',
                        'Synthetic change\n\nCo-Authored-By: Synthetic Owner <%s>\n'%identity.OWNER_EMAIL,
                        'Synthetic change\n\non-behalf-of: @synthetic <other@example.invalid>\n',
                        'Co-authored-by: Synthetic Other <other@example.invalid>'):
            with self.subTest(message=message):
                self.assertEqual(identity.commit_problems(raw(message=message)),[identity.CREDITS_ANOTHER_ACCOUNT])

    def test_ordinary_text_about_co_authors_is_admitted(self):
        for message in ('Describe co-authored-by handling\n','Synthetic change\n\nRemoves the Co-authored-by: trailer.\n',
                        'Synthetic change\n\nSigned-off-by: Synthetic Owner <%s>\n'%identity.OWNER_EMAIL,''):
            with self.subTest(message=message):
                self.assertEqual(identity.commit_problems(raw(message=message)),[])

    def test_message_text_cannot_stand_in_for_headers(self):
        body='Synthetic change\n\nauthor Synthetic Owner <%s> 1700000000 +0000\n'%identity.OWNER_EMAIL
        self.assertEqual(identity.commit_problems(raw(author=OTHER,message=body)),[identity.UNAPPROVED_AUTHOR])

    def test_signature_headers_do_not_hide_identities(self):
        signature=b'gpgsig -----BEGIN PGP SIGNATURE-----\n \n synthetic\n -----END PGP SIGNATURE-----\n'
        self.assertEqual(identity.commit_problems(raw(extra=signature)),[])
        self.assertEqual(identity.commit_problems(raw(committer=OTHER,extra=signature)),[identity.UNAPPROVED_COMMITTER])

    def test_missing_identity_headers_are_refused(self):
        self.assertEqual(identity.commit_problems(b'tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\n\nSynthetic\n'),
                         [identity.UNAPPROVED_AUTHOR,identity.UNAPPROVED_COMMITTER])

    def test_every_reason_is_reported_for_one_commit(self):
        message='Synthetic change\n\nCo-authored-by: Synthetic Other <other@example.invalid>\n'
        self.assertEqual(identity.commit_problems(raw(OTHER,OTHER,message)),
                         [identity.UNAPPROVED_AUTHOR,identity.UNAPPROVED_COMMITTER,identity.CREDITS_ANOTHER_ACCOUNT])

class RepositoryControls(unittest.TestCase):
    def setUp(self):
        self.directory=tempfile.TemporaryDirectory();self.root=Path(self.directory.name)
        self.addCleanup(self.directory.cleanup)
        self.git('init','-q','-b','main')

    def git(self,*args):
        return subprocess.run(['git','-c','commit.gpgsign=false','-c','core.hooksPath=',*args],cwd=self.root,
                              stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True).stdout.decode().strip()

    def commit(self,message,author=OWNER,committer=OWNER):
        self.git('-c','user.name='+committer[0],'-c','user.email='+committer[1],'commit','-q','--allow-empty',
                 '--cleanup=verbatim','--author=%s <%s>'%author,'-m',message)
        return self.git('rev-parse','HEAD')

    def test_only_commits_the_merge_would_add_are_examined(self):
        # An already published refusal stays the base branch's concern, not the proposal's.
        self.commit('Synthetic base',author=OTHER);base=self.git('rev-parse','HEAD')
        self.git('checkout','-q','-b','proposal')
        first=self.commit('Synthetic proposal');second=self.commit('Synthetic follow-up')
        self.assertEqual(identity.check('proposal',base,self.root),(2,[]))
        self.assertEqual(identity.check('proposal',None,self.root),(3,[(base,identity.UNAPPROVED_AUTHOR)]))
        self.assertEqual(identity.commits('proposal',base,self.root),[second,first])

    def test_refusals_in_a_proposal_name_each_commit(self):
        self.commit('Synthetic base');base=self.git('rev-parse','HEAD')
        self.git('checkout','-q','-b','proposal')
        agent=self.commit('Synthetic agent change',author=LOGIN_ONLY,committer=LOGIN_ONLY)
        self.commit('Synthetic owner change')
        credited=self.commit('Synthetic credited change\n\nCo-authored-by: Synthetic Other <other@example.invalid>\n')
        count,refused=identity.check('proposal',base,self.root)
        self.assertEqual(count,3)
        self.assertEqual(sorted(refused),sorted([(agent,identity.UNAPPROVED_AUTHOR),(agent,identity.UNAPPROVED_COMMITTER),
                                                 (credited,identity.CREDITS_ANOTHER_ACCOUNT)]))

    def test_merges_of_the_base_into_a_proposal_are_admitted(self):
        self.commit('Synthetic base');self.git('checkout','-q','-b','proposal');self.commit('Synthetic proposal')
        self.git('checkout','-q','main');self.commit('Synthetic later base');base=self.git('rev-parse','HEAD')
        self.git('checkout','-q','proposal')
        self.git('-c','user.name='+OWNER[0],'-c','user.email='+OWNER[1],'merge','-q','--no-ff','-m','Merge synthetic base','main')
        self.assertEqual(identity.check('proposal',base,self.root),(2,[]))

    def test_an_empty_range_passes_and_an_unknown_revision_fails_closed(self):
        self.commit('Synthetic base')
        self.assertEqual(identity.check('HEAD','HEAD',self.root),(0,[]))
        with self.assertRaises(subprocess.CalledProcessError):identity.check('synthetic-missing',None,self.root)

    def test_scan_allowance_fails_closed(self):
        self.commit('Synthetic base');self.commit('Synthetic second')
        original=identity.MAX_COMMITS;identity.MAX_COMMITS=1
        try:
            with self.assertRaises(ValueError):identity.check('HEAD',None,self.root)
        finally:identity.MAX_COMMITS=original

if __name__=='__main__':
    unittest.main()
