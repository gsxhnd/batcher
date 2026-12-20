package store

import (
	"testing"

	"github.com/stretchr/testify/assert"
	"github.com/stretchr/testify/require"
)

func TestThemeRoundTrip(t *testing.T) {
	db, err := OpenDir(t.TempDir())
	require.NoError(t, err)
	t.Cleanup(func() { _ = db.Close() })

	got, err := db.Theme()
	require.NoError(t, err)
	assert.Empty(t, got, "没有记录时返回空串")

	require.NoError(t, db.SetTheme("aurora"))
	got, err = db.Theme()
	require.NoError(t, err)
	assert.Equal(t, "aurora", got)

	require.NoError(t, db.SetTheme("ocean"))
	got, err = db.Theme()
	require.NoError(t, err)
	assert.Equal(t, "ocean", got)
}
