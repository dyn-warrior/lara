# Security

Please report security problems privately: open the **Security** tab of this repository and choose **Report a
vulnerability**. Include the version, the steps and what an attacker could do. Do not open a public issue.

Only the latest release gets security fixes.

## How Lara handles sensitive data

- API keys and sign-ins stay on the computer, in `%APPDATA%\Lara` (Windows) or `~/Library/Application Support/Lara` (Mac), outside every project. Lara sends a key only to the
  service it belongs to.
- Projects and footage stay on the computer. The AI service you choose receives what it needs to answer: your messages,
  the timeline and the frames it looks at.
- Lara never sees your account password. Signing in happens in your browser.
- The local MCP server accepts connections from this computer only and asks for a token made on it.
