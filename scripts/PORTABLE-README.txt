Workspace portable - Windows x64

1. Extract the whole Workspace folder to a writable directory.
2. Start app-template.exe. Windows WebView2 Runtime must already be installed.
3. Runtime settings, default vault, credentials and browser data live in data/.
4. Before moving or replacing the folder, stop the Agent service in Workspace
   and exit Workspace. Keep the complete data/ directory.
5. Internal vault registrations relocate on the next start after a move.
   Pending maintenance jobs are cancelled; prepare and review them again.
   External vault registrations and Windows login startup paths do not relocate.
6. Credentials use Windows DPAPI. Moving to another account or machine requires
   new credentials; copying data/ alone does not migrate authorization.
7. plan-mcp.exe is the MCP client. Configure it using Workspace's Agent guide.

No runtime data or credentials are included in this archive.
