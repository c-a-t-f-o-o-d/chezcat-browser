"""Admit only approved author, committer and co-author identities to main.

GitHub credits a commit to every account it can match from the author field, the
committer field and any `Co-authored-by` or `on-behalf-of` trailer. An address in
GitHub's noreply form resolves to whichever account holds that login, including an
unrelated one. This check therefore accepts an exact allowlist and no trailers.
It reads commit objects only; it does not check out, build or run their content.
"""
import argparse
import re
import subprocess
import sys
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]
OWNER_EMAIL='21222662+c-a-t-f-o-o-d@users.noreply.github.com'
ACTIONS_EMAIL='41898282+github-actions[bot]@users.noreply.github.com'
# GitHub commits merges made on its site as itself, with the merging account as author.
PLATFORM_COMMITTER_EMAIL='noreply@github.com'
AUTHOR_EMAILS=frozenset((OWNER_EMAIL,ACTIONS_EMAIL))
COMMITTER_EMAILS=AUTHOR_EMAILS|{PLATFORM_COMMITTER_EMAIL}
ATTRIBUTION_TRAILER=re.compile(rb'^[ \t]*(co-authored-by|on-behalf-of)[ \t]*:',re.IGNORECASE|re.MULTILINE)
# A finite allowance well above the complete history; exceeding it fails closed.
MAX_COMMITS=100000
UNAPPROVED_AUTHOR='author is not an approved identity'
UNAPPROVED_COMMITTER='committer is not an approved identity'
CREDITS_ANOTHER_ACCOUNT='message credits another account with a Co-authored-by or on-behalf-of trailer'

def git(*args,root=None,data=None):
    return subprocess.run(['git',*args],cwd=root or ROOT,input=data,stdout=subprocess.PIPE,check=True).stdout

def identity_email(line):
    """Return the address of a raw `author` or `committer` header line."""
    # Git reads the first bracketed address. Require exactly one so that no
    # second address can be shown to this check instead.
    if line.count(b'<')!=1 or line.count(b'>')!=1:return None
    start=line.find(b'<');end=line.find(b'>')
    if end<start:return None
    try:return line[start+1:end].decode('utf-8')
    except UnicodeDecodeError:return None

def commit_problems(raw):
    """List the fixed reasons a raw commit object is refused; empty when admitted."""
    head,_,message=raw.partition(b'\n\n')
    author=committer=None
    for line in head.split(b'\n'):
        if line.startswith(b'author ') and author is None:author=identity_email(line)
        elif line.startswith(b'committer ') and committer is None:committer=identity_email(line)
    problems=[]
    if author not in AUTHOR_EMAILS:problems.append(UNAPPROVED_AUTHOR)
    if committer not in COMMITTER_EMAILS:problems.append(UNAPPROVED_COMMITTER)
    if ATTRIBUTION_TRAILER.search(message):problems.append(CREDITS_ANOTHER_ACCOUNT)
    return problems

def commits(head,base=None,root=None):
    """Commit ids reachable from head and, when a base is given, not from it."""
    args=['rev-list',head+'^{commit}']
    if base:args+=['--not',base+'^{commit}']
    ids=git(*args,root=root).decode('ascii').split()
    if len(ids)>MAX_COMMITS:raise ValueError('Commit identity scan exceeds its finite allowance.')
    return ids

def check(head,base=None,root=None):
    """Return (commit count, [(commit id, reason), ...]) for the examined range."""
    ids=commits(head,base,root)
    if not ids:return 0,[]
    # One Git batch avoids spawning a process for every commit.
    payload=git('cat-file','--batch',root=root,data=''.join(i+'\n' for i in ids).encode('ascii'))
    at=0;refused=[]
    for commit in ids:
        end=payload.find(b'\n',at)
        fields=payload[at:end].split() if end>=0 else []
        if len(fields)!=3 or fields[0].decode('ascii','replace')!=commit or fields[1]!=b'commit':
            raise ValueError('Cannot verify commit identity scan input.')
        size=int(fields[2]);at=end+1
        if payload[at+size:at+size+1]!=b'\n':raise ValueError('Truncated commit identity scan input.')
        refused.extend((commit,problem) for problem in commit_problems(payload[at:at+size]))
        at+=size+1
    if at!=len(payload):raise ValueError('Unexpected commit identity scan output.')
    return len(ids),refused

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--head',default='HEAD',help='Newest commit to examine.')
    parser.add_argument('--base',help='Examine only commits not reachable from this revision.')
    args=parser.parse_args()
    try:count,refused=check(args.head,args.base)
    except (ValueError,OSError,subprocess.CalledProcessError) as error:
        print('Commit identity check failed: '+str(error),file=sys.stderr);raise SystemExit(1)
    if refused:
        # Report the commit and a fixed reason only: commit text and addresses are
        # not repeated into a public log.
        for commit,problem in refused:print(commit[:12]+': '+problem,file=sys.stderr)
        print('Commit identity check failed: '+str(len({commit for commit,_ in refused}))+' of '+str(count)
              +' commits are refused. Commit as the repository owner through the verified GitHub noreply'
              ' identity and remove co-author trailers, then rewrite the branch.',file=sys.stderr)
        raise SystemExit(1)
    print('Commit identities: PASS ('+str(count)+' commits; approved authors, committers and no co-author trailers).')
